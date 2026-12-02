use anyhow::{bail, ensure, Context, Result};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{Mutex as AsyncMutex, Semaphore},
    time::timeout,
};
const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
const REFRESH_BACKOFF: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const FAILURE_BACKOFF: Duration = Duration::from_secs(60);
const REFUSED_BACKOFF: Duration = Duration::from_secs(5);
const MAX_ENTRIES: usize = 40_000;
const VERIFIED_FOR: Duration = Duration::from_secs(600);
const RECHECK_ALIVE: Duration = Duration::from_secs(240);
const RECHECK_DEAD: Duration = Duration::from_secs(600);
const DEMAND_WINDOW: Duration = Duration::from_secs(600);
const VERIFY_PARALLEL: usize = 128;
const VERIFY_TARGET: (&str, u16) = ("1.1.1.1", 80);
const RACERS: u32 = 3;
const RACER_ATTEMPTS: usize = 4;
const RACER_STAGGER: Duration = Duration::from_millis(1000);
static VERIFYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Debug)]
struct Rejected {
    version: u8,
    code: u8,
}
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SOCKS{} CONNECT rejected, code={}",
            self.version, self.code
        )
    }
}
impl std::error::Error for Rejected {}

#[derive(Clone, Copy)]
enum Outcome {
    Connected,
    Refused,
    Dead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Endpoint {
    pub address: SocketAddr,
    version: u8,
}
#[derive(Default)]
struct Pool {
    entries: VecDeque<Endpoint>,
    loaded: Option<Instant>,
    last_attempt: Option<Instant>,
    cooldown: HashMap<Endpoint, Instant>,
    reachable: HashMap<Endpoint, Instant>,
    checked: HashMap<Endpoint, Instant>,
    demand: Option<Instant>,
    sources: usize,
    attempts: u64,
    successes: u64,
}
impl Pool {
    fn needs_refresh(&self) -> bool {
        self.loaded.is_none_or(|t| t.elapsed() >= REFRESH_INTERVAL)
            && self
                .last_attempt
                .is_none_or(|t| t.elapsed() >= REFRESH_BACKOFF)
    }
    fn merge(&mut self, entries: Vec<Endpoint>, sources: usize) {
        let mut seen = HashSet::new();
        let mut merged: VecDeque<_> = entries
            .into_iter()
            .filter(|e| seen.insert(*e))
            .take(MAX_ENTRIES)
            .collect();

        for (&endpoint, checked) in &self.reachable {
            if checked.elapsed() < VERIFIED_FOR
                && merged.len() < MAX_ENTRIES
                && seen.insert(endpoint)
            {
                merged.push_back(endpoint);
            }
        }
        self.cooldown.retain(|e, _| seen.contains(e));
        self.reachable
            .retain(|e, t| seen.contains(e) && t.elapsed() < VERIFIED_FOR);
        self.checked.retain(|e, _| seen.contains(e));
        self.entries = merged;
        self.sources = sources;
        self.loaded = Some(Instant::now());
    }
    fn take_matching(&mut self, version: Option<u8>) -> Option<Endpoint> {
        let now = Instant::now();
        let eligible = |e: &Endpoint| {
            version.is_none_or(|v| e.version == v) && self.cooldown.get(e).is_none_or(|t| *t <= now)
        };
        let preferred = self.entries.iter().position(|e| {
            eligible(e)
                && self
                    .reachable
                    .get(e)
                    .is_some_and(|t| t.elapsed() < VERIFIED_FOR)
        });
        let index = preferred.or_else(|| self.entries.iter().position(eligible))?;
        let endpoint = self.entries.remove(index)?;

        self.entries.push_back(endpoint);
        self.cooldown.insert(endpoint, now + CONNECT_TIMEOUT);
        self.attempts += 1;
        Some(endpoint)
    }
    fn result(&mut self, endpoint: Endpoint, outcome: Outcome) {
        let now = Instant::now();
        let pause = match outcome {
            Outcome::Connected => {
                self.successes += 1;
                self.reachable.insert(endpoint, now);
                Duration::from_millis(200)
            }
            Outcome::Refused => REFUSED_BACKOFF,
            Outcome::Dead => {
                self.reachable.remove(&endpoint);
                FAILURE_BACKOFF
            }
        };
        self.cooldown.insert(endpoint, now + pause);
    }
    fn alive(&self) -> usize {
        self.reachable
            .values()
            .filter(|t| t.elapsed() < VERIFIED_FOR)
            .count()
    }
    fn next_check(&mut self) -> Option<Endpoint> {
        if self.demand.is_none_or(|t| t.elapsed() >= DEMAND_WINDOW) {
            return None;
        }
        let now = Instant::now();
        let due = self.entries.iter().copied().find(|e| {
            self.cooldown.get(e).is_none_or(|t| *t <= now)
                && self.checked.get(e).is_none_or(|t| {
                    t.elapsed()
                        >= if self.reachable.contains_key(e) {
                            RECHECK_ALIVE
                        } else {
                            RECHECK_DEAD
                        }
                })
        })?;
        self.checked.insert(due, now);
        Some(due)
    }
    fn verified(&mut self, endpoint: Endpoint, alive: bool) {
        if alive {
            self.reachable.insert(endpoint, Instant::now());
        } else {
            self.reachable.remove(&endpoint);
        }
    }
}
fn pool() -> &'static Mutex<Pool> {
    static P: OnceLock<Mutex<Pool>> = OnceLock::new();
    P.get_or_init(Default::default)
}
fn lock() -> std::sync::MutexGuard<'static, Pool> {
    pool().lock().unwrap_or_else(|e| e.into_inner())
}
fn refresh_gate() -> &'static AsyncMutex<()> {
    static G: AsyncMutex<()> = AsyncMutex::const_new(());
    &G
}
fn public(addr: SocketAddr) -> bool {
    addr.port() != 0
        && match addr.ip() {
            IpAddr::V4(ip) => {
                !ip.is_private()
                    && !ip.is_loopback()
                    && !ip.is_link_local()
                    && !ip.is_unspecified()
                    && !ip.is_multicast()
                    && !ip.is_broadcast()
                    && !ip.is_documentation()
                    && ip.octets()[0] != 0
                    && ip.octets()[0] < 224
                    && !(ip.octets()[0] == 100 && (64..=127).contains(&ip.octets()[1]))
            }
            IpAddr::V6(_) => false,
        }
}
fn parse(text: &str, version: u8) -> Vec<Endpoint> {
    let mut seen = HashSet::new();
    text.lines()
        .take(100_000)
        .filter_map(|line| {
            let line = line.trim();
            let line = line
                .strip_prefix(if version == 5 {
                    "socks5://"
                } else {
                    "socks4://"
                })
                .unwrap_or(line);
            let address: SocketAddr = line.parse().ok()?;
            let e = Endpoint { address, version };
            (public(address) && seen.insert(e)).then_some(e)
        })
        .take(20_000)
        .collect()
}
fn feeds(version: u8) -> Vec<(&'static str, String)> {
    vec![
        ("monosans", format!("https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/socks{version}.txt")),
        ("proxifly", format!("https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/protocols/socks{version}/data.txt")),
        ("proxyscrape", format!("https://raw.githubusercontent.com/proxyscrape/free-proxy-list/main/proxies/protocols/socks{version}/data.txt")),
        ("speedx", format!("https://raw.githubusercontent.com/TheSpeedX/PROXY-List/master/socks{version}.txt")),
    ]
}
fn cdn_mirror(url: &str) -> Result<String> {
    let parts: Vec<_> = url
        .strip_prefix("https://raw.githubusercontent.com/")
        .context("Unsupported proxy feed URL")?
        .splitn(4, '/')
        .collect();
    ensure!(parts.len() == 4, "Invalid proxy feed URL");
    Ok(format!(
        "https://cdn.jsdelivr.net/gh/{}@{}/{}",
        parts[..2].join("/"),
        parts[2],
        parts[3]
    ))
}
async fn download(client: &reqwest::Client, url: &str) -> Result<String> {
    let mut response = client
        .get(url)
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .send()
        .await?
        .error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            data.len() + chunk.len() <= 2_000_000,
            "proxy list too large"
        );
        data.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8(data)?)
}
async fn fetch_lists() -> Result<(Vec<Endpoint>, usize)> {
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::limited(2))
        .user_agent("OmarProxy/0.1")
        .build()?;
    let mut tasks = tokio::task::JoinSet::new();
    for version in [5, 4] {
        for (name, url) in feeds(version) {
            let http = http.clone();
            tasks.spawn(async move {
                let body = match download(&http, &url).await {
                    Ok(body) => Ok(body),
                    Err(_) => match cdn_mirror(&url) {
                        Ok(mirror) => download(&http, &mirror).await,
                        Err(e) => Err(e),
                    },
                };
                match body {
                    Ok(body) => {
                        let entries = parse(&body, version);
                        tracing::info!(
                            source = name,
                            version,
                            addresses = entries.len(),
                            "SOCKS feed downloaded"
                        );
                        entries
                    }
                    Err(e) => {
                        tracing::warn!(source=name, version, error=%e, "SOCKS feed unavailable");
                        Vec::new()
                    }
                }
            });
        }
    }
    let mut entries = Vec::new();
    let mut sources = 0;
    while let Some(result) = tasks.join_next().await {
        if let Ok(list) = result {
            if !list.is_empty() {
                sources += 1;
                entries.extend(list);
            }
        }
    }
    ensure!(
        !entries.is_empty(),
        "SOCKS-списки недоступны. Прямое подключение не используется."
    );

    entries.sort_by_cached_key(|_| uuid::Uuid::new_v4());
    Ok((entries, sources))
}
async fn update(force: bool) -> Result<usize> {
    let _gate = refresh_gate().lock().await;
    {
        let p = lock();
        if (!force && !p.needs_refresh())
            || p.loaded
                .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
        {
            return Ok(p.entries.len());
        }
    }
    lock().last_attempt = Some(Instant::now());
    let (entries, sources) = fetch_lists().await?;
    let mut p = lock();
    p.merge(entries, sources);
    tracing::info!(
        addresses = p.entries.len(),
        feeds = sources,
        "SOCKS pool refreshed"
    );
    Ok(p.entries.len())
}
pub async fn refresh() -> Result<usize> {
    update(true).await
}
pub async fn maintain() {
    let mut tick = tokio::time::interval(REFRESH_INTERVAL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        if let Err(e) = update(false).await {
            tracing::warn!(error=%e, "SOCKS refresh failed; previous pool retained");
        }
    }
}
pub async fn verify() {
    VERIFYING.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut running = tokio::task::JoinSet::new();
    loop {
        while running.len() < VERIFY_PARALLEL {
            let Some(endpoint) = ({ lock().next_check() }) else {
                break;
            };
            running.spawn(async move {
                let alive = timeout(CONNECT_TIMEOUT, async {
                    let mut stream = TcpStream::connect(endpoint.address).await?;
                    handshake(&mut stream, endpoint, VERIFY_TARGET.0, VERIFY_TARGET.1).await
                })
                .await
                .is_ok_and(|result| result.is_ok());
                (endpoint, alive)
            });
        }
        match running.join_next().await {
            Some(Ok((endpoint, alive))) => lock().verified(endpoint, alive),
            Some(Err(_)) => {}
            None => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
}
pub fn demand() {
    lock().demand = Some(Instant::now());
}
pub fn summary() -> String {
    let p = lock();
    let age = p
        .loaded
        .map(|t| format!("{} с назад", t.elapsed().as_secs()))
        .unwrap_or_else(|| "ещё не обновлены".into());
    format!(
        "§f§lSOCKS\n§7адресов §f{} §8· §7рабочих §a{} §8· §7проверено §f{}\n§7списков §f{} §8· §7CONNECT §f{}/{} §8· §7обновлено §f{age}",
        p.entries.len(),
        p.alive(),
        p.checked.len(),
        p.sources,
        p.successes,
        p.attempts
    )
}
async fn pick() -> Result<Endpoint> {
    pick_matching(None).await
}

async fn pick_matching(version: Option<u8>) -> Result<Endpoint> {
    let (refresh, empty) = {
        let mut p = lock();
        p.demand = Some(Instant::now());
        (p.needs_refresh(), p.entries.is_empty())
    };
    if empty {
        if let Err(e) = update(false).await {
            if lock().entries.is_empty() {
                return Err(e);
            }
        }
    } else if refresh {
        tokio::spawn(async {
            if let Err(e) = update(false).await {
                tracing::debug!(error=%e, "SOCKS background refresh failed");
            }
        });
    }
    for _ in 0..4 {
        if let Some(endpoint) = { lock().take_matching(version) } {
            return Ok(endpoint);
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    bail!("SOCKS временно недоступны: адреса на проверке или паузе после ошибки. /settings proxy refresh")
}

pub async fn pick_socks5() -> Result<Endpoint> {
    pick_matching(Some(5)).await
}

pub fn report(endpoint: Endpoint, success: bool) {
    let outcome = if success {
        Outcome::Connected
    } else {
        Outcome::Dead
    };
    lock().result(endpoint, outcome);
}

async fn handshake(s: &mut TcpStream, e: Endpoint, host: &str, port: u16) -> Result<()> {
    ensure!(
        !host.is_empty() && host.len() <= 253 && !host.as_bytes().contains(&0),
        "Invalid SOCKS target"
    );
    if e.version == 5 {
        s.write_all(&[5, 1, 0]).await?;
        let mut greeting = [0; 2];
        s.read_exact(&mut greeting).await?;
        ensure!(greeting == [5, 0], "SOCKS5 authentication unsupported");
        let mut request = vec![5, 1, 0];
        match host.parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) => {
                request.push(1);
                request.extend_from_slice(&ip.octets());
            }
            Ok(IpAddr::V6(ip)) => {
                request.push(4);
                request.extend_from_slice(&ip.octets());
            }
            Err(_) => {
                request.extend_from_slice(&[3, host.len() as u8]);
                request.extend_from_slice(host.as_bytes());
            }
        }
        request.extend_from_slice(&port.to_be_bytes());
        s.write_all(&request).await?;
        let mut reply = [0; 4];
        s.read_exact(&mut reply).await?;
        ensure!(reply[0] == 5, "SOCKS5 invalid reply");
        if reply[1] != 0 {
            return Err(Rejected {
                version: 5,
                code: reply[1],
            }
            .into());
        }
        let length = match reply[3] {
            1 => 4,
            4 => 16,
            3 => s.read_u8().await? as usize,
            _ => bail!("SOCKS5 invalid address"),
        };
        let mut discard = vec![0; length + 2];
        s.read_exact(&mut discard).await?;
    } else {
        let ip = host.parse::<std::net::Ipv4Addr>().ok();
        let mut request = vec![4, 1];
        request.extend_from_slice(&port.to_be_bytes());
        request.extend_from_slice(&ip.map_or([0, 0, 0, 1], |v| v.octets()));
        request.push(0);
        if ip.is_none() {
            request.extend_from_slice(host.as_bytes());
            request.push(0);
        }
        s.write_all(&request).await?;
        let mut reply = [0; 8];
        s.read_exact(&mut reply).await?;
        ensure!(reply[0] == 0, "SOCKS4 invalid reply");
        if reply[1] != 90 {
            return Err(Rejected {
                version: 4,
                code: reply[1],
            }
            .into());
        }
    }
    Ok(())
}
async fn dial_endpoint(endpoint: Endpoint, host: &str, port: u16) -> Result<TcpStream> {
    let result = timeout(CONNECT_TIMEOUT, async {
        let mut stream = TcpStream::connect(endpoint.address).await?;
        handshake(&mut stream, endpoint, host, port).await?;
        Ok::<_, anyhow::Error>(stream)
    })
    .await
    .context("SOCKS CONNECT timeout")
    .and_then(|r| r);
    let outcome = match &result {
        Ok(_) => Outcome::Connected,
        Err(e) if e.is::<Rejected>() => Outcome::Refused,
        Err(_) => Outcome::Dead,
    };
    lock().result(endpoint, outcome);
    result
}

async fn resolve(host: &str, port: u16) -> String {
    if host.parse::<IpAddr>().is_ok() {
        return host.into();
    }
    match timeout(Duration::from_secs(3), tokio::net::lookup_host((host, port))).await {
        Ok(Ok(mut addresses)) => addresses
            .find(SocketAddr::is_ipv4)
            .map_or_else(|| host.into(), |address| address.ip().to_string()),
        _ => host.into(),
    }
}

async fn wait_for_verified() {
    if !VERIFYING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    for _ in 0..32 {
        {
            let p = lock();
            if p.alive() > 0 || p.entries.is_empty() {
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub async fn connect(
    host: &str,
    port: u16,
    enabled: bool,
    route: &mut Option<Endpoint>,
) -> Result<TcpStream> {
    if !enabled && route.is_none() {
        return timeout(Duration::from_secs(10), TcpStream::connect((host, port)))
            .await
            .context("TCP timeout")?
            .map_err(Into::into);
    }
    let target = resolve(host, port).await;
    if let Some(endpoint) = *route {
        match dial_endpoint(endpoint, &target, port).await {
            Ok(stream) => return Ok(stream),
            Err(e) if enabled && !e.is::<Rejected>() => *route = None,
            Err(e) => return Err(e),
        }
    }
    demand();
    if lock().entries.is_empty() {
        if let Err(e) = update(false).await {
            if lock().entries.is_empty() {
                return Err(e);
            }
        }
    }
    wait_for_verified().await;
    static LIMIT: Semaphore = Semaphore::const_new(32);
    let mut attempts = tokio::task::JoinSet::new();

    for racer in 0..RACERS {
        let target = target.clone();
        attempts.spawn(async move {
            tokio::time::sleep(RACER_STAGGER * racer).await;
            let mut last_error = String::new();
            for _ in 0..RACER_ATTEMPTS {
                let _permit = LIMIT.acquire().await?;
                let endpoint = pick().await?;
                match dial_endpoint(endpoint, &target, port).await {
                    Ok(stream) => return Ok::<_, anyhow::Error>((stream, endpoint)),
                    Err(e) => last_error = format!("{e:#}"),
                }
            }
            bail!("{last_error}")
        });
    }
    let mut last_error = String::new();
    while let Some(result) = attempts.join_next().await {
        match result {
            Ok(Ok((stream, endpoint))) => {
                *route = Some(endpoint);
                attempts.abort_all();
                tracing::debug!(host, port, "TCP через SOCKS установлен");
                return Ok(stream);
            }
            Ok(Err(e)) => last_error = format!("{e:#}"),
            Err(e) => last_error = e.to_string(),
        }
    }
    bail!("SOCKS: подключение не удалось: {last_error}")
}
#[cfg(test)]
pub async fn status(host: &str, port: u16, enabled: bool) -> Result<crate::versions::Status> {
    use crate::protocol::*;
    use bytes::BufMut;
    use std::io::Cursor;
    let mut stream = connect(host, port, enabled, &mut None).await?;
    timeout(Duration::from_secs(5), async {
        let mut h = packet(0);
        write_varint(&mut h, 774);
        write_string(&mut h, host);
        h.put_u16(port);
        write_varint(&mut h, 1);
        send(&mut stream, &h, -1).await?;
        send(&mut stream, &packet(0), -1).await?;
        let response = read_packet(&mut stream, -1).await?;
        let mut r = Cursor::new(response.as_ref());
        ensure!(read_varint(&mut r)? == 0, "status response");
        crate::versions::parse_status(&read_string(&mut r, 32767)?)
    })
    .await
    .context("SOCKS status timeout")?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pool_rotates_deduplicates_and_retries_after_cooldown() {
        let endpoints = parse("8.8.8.8:1080\n8.8.4.4:1080", 5);
        let mut p = Pool::default();
        p.merge(vec![endpoints[0], endpoints[0], endpoints[1]], 2);
        assert_eq!(p.entries.len(), 2);
        let first = p.take_matching(None).unwrap();
        p.result(first, Outcome::Dead);
        let second = p.take_matching(None).unwrap();
        assert_ne!(first, second);
        p.result(second, Outcome::Dead);
        assert!(p.take_matching(None).is_none());
        assert_eq!(
            p.entries.len(),
            2,
            "Failed attempts must not consume the list"
        );
        p.cooldown
            .insert(first, Instant::now() - Duration::from_secs(1));
        assert_eq!(p.take_matching(None), Some(first));
        p.result(first, Outcome::Connected);
        p.merge(vec![second], 1);
        assert!(
            p.entries.contains(&first),
            "Keep recently reachable endpoints across a partial feed failure"
        );
        assert_eq!(p.attempts, 3);
        assert_eq!(p.successes, 1);
        assert!(!p.needs_refresh());
        p.loaded = Some(Instant::now() - REFRESH_INTERVAL);
        assert!(p.needs_refresh());
    }
    #[test]
    fn cdn_preserves_repository_branch_and_path() {
        assert_eq!(
            cdn_mirror(
                "https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/socks5.txt"
            )
            .unwrap(),
            "https://cdn.jsdelivr.net/gh/monosans/proxy-list@main/proxies/socks5.txt"
        );
        assert!(cdn_mirror("https://example.com/list.txt").is_err());
    }
    #[tokio::test]
    async fn socks5_ipv4_literal_uses_ip_address_type() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut greeting = [0; 3];
            stream.read_exact(&mut greeting).await.unwrap();
            stream.write_all(&[5, 0]).await.unwrap();
            let mut request = [0; 10];
            stream.read_exact(&mut request).await.unwrap();
            assert_eq!(&request[..8], &[5, 1, 0, 1, 8, 8, 8, 8]);
            assert_eq!(&request[8..], &25565u16.to_be_bytes());
            stream
                .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
        });
        let mut stream = TcpStream::connect(address).await.unwrap();
        handshake(
            &mut stream,
            Endpoint {
                address,
                version: 5,
            },
            "8.8.8.8",
            25565,
        )
        .await
        .unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    #[ignore]
    async fn live_proxy_status() {
        let target = std::env::var("OMAR_PROXY_TEST_TARGET").expect("OMAR_PROXY_TEST_TARGET");
        let (host, port) = crate::connect::destination(&target).unwrap();
        println!(
            "direct status: {:?}",
            crate::versions::status(&host, port).await
        );
        println!("loaded {} SOCKS endpoints", refresh().await.unwrap());
        tokio::spawn(verify());
        let mut success = 0;
        for attempt in 1..=4 {
            match status(&host, port, true).await {
                Ok(response) => {
                    success += 1;
                    println!(
                        "status {attempt}: protocol {}, {}",
                        response.protocol, response.name
                    );
                }
                Err(e) => println!("status {attempt}: {e:#}"),
            }
        }
        println!("Minecraft status responses: {success}/4; {}", summary());
    }
    #[tokio::test]
    #[ignore]
    async fn live_socks_tunnels() {
        let target = std::env::var("OMAR_PROXY_TEST_TCP").unwrap_or("one.one.one.one:80".into());
        let (host, port) = crate::connect::destination(&target).unwrap();
        println!("loaded {} SOCKS endpoints", refresh().await.unwrap());
        tokio::spawn(verify());
        let mut success = 0;
        for attempt in 1..=12 {
            let started = Instant::now();
            let mut route = None;
            match connect(&host, port, true, &mut route).await {
                Ok(_) => {
                    success += 1;
                    println!("tunnel {attempt}: {:?} via {route:?}", started.elapsed());
                }
                Err(e) => println!("tunnel {attempt}: {:?} {e:#}", started.elapsed()),
            }
        }
        println!("tunnels: {success}/12; {}", summary());
    }
    #[test]
    fn socks5_selection_does_not_consume_socks4() {
        let endpoints = parse("8.8.8.8:1080\n8.8.4.4:1080", 4);
        let mut p = Pool::default();
        p.merge(
            vec![
                endpoints[0],
                Endpoint {
                    version: 5,
                    ..endpoints[1]
                },
            ],
            2,
        );
        let socks5 = p.take_matching(Some(5)).unwrap();
        assert_eq!(socks5.version, 5);
        let socks4 = p.take_matching(None).unwrap();
        assert_eq!(socks4.version, 4);

        let mut only_socks4 = Pool::default();
        only_socks4.merge(vec![endpoints[0]], 1);
        assert!(only_socks4.take_matching(Some(5)).is_none());
        assert_eq!(only_socks4.take_matching(None), Some(endpoints[0]));
    }

    #[test]
    fn checks_feed_the_preferred_set_only_while_socks_is_used() {
        let endpoints = parse("8.8.8.8:1080\n8.8.4.4:1080\n9.9.9.9:1080", 5);
        let mut p = Pool::default();
        p.merge(endpoints.clone(), 1);
        assert!(p.next_check().is_none(), "Idle proxy must not scan");
        p.demand = Some(Instant::now());
        let checks: Vec<_> = std::iter::from_fn(|| p.next_check()).collect();
        assert_eq!(checks, endpoints, "Every endpoint is checked once");
        p.verified(endpoints[0], false);
        p.verified(endpoints[2], true);
        assert_eq!(p.alive(), 1);
        assert_eq!(p.take_matching(None), Some(endpoints[2]));

        p.result(endpoints[2], Outcome::Refused);
        assert_eq!(p.alive(), 1);
        p.result(endpoints[2], Outcome::Dead);
        assert_eq!(p.alive(), 0);
    }
    #[tokio::test]
    async fn target_refusal_is_told_apart_from_a_dead_endpoint() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0; 3];
            s.read_exact(&mut b).await.unwrap();
            s.write_all(&[5, 0]).await.unwrap();
            let mut request = [0; 10];
            s.read_exact(&mut request).await.unwrap();
            s.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
        });
        let mut s = TcpStream::connect(address).await.unwrap();
        let endpoint = Endpoint {
            address,
            version: 5,
        };
        let error = handshake(&mut s, endpoint, "8.8.8.8", 25565)
            .await
            .unwrap_err();
        assert!(error.is::<Rejected>());
        assert_eq!(error.to_string(), "SOCKS5 CONNECT rejected, code=5");
        assert_eq!(resolve("8.8.8.8", 25565).await, "8.8.8.8");
        assert_eq!(resolve("localhost", 25565).await, "127.0.0.1");
    }
    #[test]
    fn lists_are_bounded_and_public() {
        let p = parse(
            "8.8.8.8:1080\n8.8.8.8:1080\n127.0.0.1:80\n10.0.0.1:80\ninvalid\n8.8.4.4:0\n",
            5,
        );
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].version, 5);
    }
    #[tokio::test]
    async fn socks5_connect() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0; 3];
            s.read_exact(&mut b).await.unwrap();
            assert_eq!(b, [5, 1, 0]);
            s.write_all(&[5, 0]).await.unwrap();
            let mut h = [0; 5];
            s.read_exact(&mut h).await.unwrap();
            assert_eq!(&h[..4], &[5, 1, 0, 3]);
            let mut rest = vec![0; h[4] as usize + 2];
            s.read_exact(&mut rest).await.unwrap();
            assert_eq!(&rest[..rest.len() - 2], b"example.org");
            s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
        });
        let mut s = TcpStream::connect(address).await.unwrap();
        handshake(
            &mut s,
            Endpoint {
                address,
                version: 5,
            },
            "example.org",
            25565,
        )
        .await
        .unwrap();
        server.await.unwrap();
    }
    #[tokio::test]
    async fn socks4_connect() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0; 9];
            s.read_exact(&mut b).await.unwrap();
            assert_eq!(&b[..2], &[4, 1]);
            assert_eq!(&b[4..8], &[8, 8, 8, 8]);
            s.write_all(&[0, 90, 0, 0, 0, 0, 0, 0]).await.unwrap();
        });
        let mut s = TcpStream::connect(address).await.unwrap();
        handshake(
            &mut s,
            Endpoint {
                address,
                version: 4,
            },
            "8.8.8.8",
            25565,
        )
        .await
        .unwrap();
        server.await.unwrap();
    }
}
