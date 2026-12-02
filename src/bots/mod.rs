pub mod chat_feed;
pub(crate) use client::incoming_chat;
mod client;
mod control;
mod dialog;
mod entities;
pub mod follow;
pub mod formation;
mod ghast;
mod inventory;
pub mod manual_map;
mod pathfind;
mod physics;
mod proxy;
pub mod settings;
pub mod tab;
mod world;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
};
use tokio::{task::JoinHandle, time::Duration};

pub fn start_proxy_refresh() {
    tokio::spawn(proxy::maintain());
    tokio::spawn(proxy::verify());
}

pub fn warm_proxies() {
    proxy::demand();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotStatus {
    Connecting,
    Configuring,
    Online,
    WaitingToReconnect,
}

#[derive(Debug)]
struct ServerShutdown;

impl std::fmt::Display for ServerShutdown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("сервер остановлен")
    }
}
impl std::error::Error for ServerShutdown {}

fn is_shutdown_reason(value: &str) -> bool {
    matches!(
        value.trim(),
        "multiplayer.disconnect.server_shutdown"
            | "Server closed"
            | "Server restarting"
            | "Server is restarting"
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub online: usize,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quota {
    pub online: usize,
    pub limit: usize,
}

static GROUNDED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn grounded() -> std::sync::MutexGuard<'static, HashSet<String>> {
    GROUNDED
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub fn set_grounded(name: &str, on_ground: bool) {
    let mut set = grounded();
    if on_ground {
        if !set.contains(name) {
            set.insert(name.to_owned());
        }
    } else {
        set.remove(name);
    }
}

pub fn grounded_on(owner: &str, server: &str) -> usize {
    let m = lock();
    let set = grounded();
    m.bots
        .iter()
        .filter(|b| {
            b.owner == owner
                && b.server == server
                && *b.status.lock().unwrap_or_else(|e| e.into_inner()) == BotStatus::Online
                && set.contains(&b.name)
        })
        .count()
}

pub fn counts(owner: &str) -> Counts {
    let mut m = lock();
    m.prune();
    Counts {
        online: m
            .bots
            .iter()
            .filter(|b| {
                b.owner == owner
                    && *b.status.lock().unwrap_or_else(|e| e.into_inner()) == BotStatus::Online
            })
            .count(),
        total: used(&m, Some(owner)),
    }
}

struct Bot {
    owner: String,
    server: String,
    follow: follow::Follow,
    name: String,
    status: Arc<Mutex<BotStatus>>,
    chat: tokio::sync::mpsc::Sender<control::ChatJob>,
    actions: tokio::sync::mpsc::Sender<control::Action>,
    task: JoinHandle<()>,
}

struct Spawner {
    owner: String,
    pending: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}
fn short_reason(reason: &str) -> String {
    let first = reason.lines().next().unwrap_or("").trim();
    let mut short = String::new();
    let mut depth = 0usize;
    for c in first.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => short.push(c),
            _ => {}
        }
    }
    let mut short = short.split_whitespace().collect::<Vec<_>>().join(" ");
    for (from, to) in [
        ("кик в игровой фазе: ", "кик: "),
        ("соединение оборвалось посреди пакета", "обрыв посреди пакета"),
        ("сервер оборвал соединение", "оборвал соединение"),
        ("ни один SOCKS-прокси не подключился: ", "SOCKS: "),
    ] {
        short = short.replace(from, to);
    }
    let short = short.trim_end_matches([' ', ':']).to_owned();
    match short.chars().count() {
        0 => "без причины".into(),
        n if n > 70 => format!("{}..", short.chars().take(68).collect::<String>()),
        _ => short,
    }
}

#[derive(Default)]
struct Report {
    errors: VecDeque<String>,
    notices: VecDeque<String>,
    spawned: Vec<String>,
    last_spawn: Option<std::time::Instant>,
    skipped: usize,
    failed: u64,
    note: String,
}
#[derive(Default)]
struct Manager {
    bots: Vec<Bot>,
    spawners: Vec<Spawner>,
    reports: HashMap<String, Report>,
    inventory_mirrors: HashSet<(String, String)>,
}
static NEXT_NAME: AtomicU64 = AtomicU64::new(1);

fn manager() -> &'static Mutex<Manager> {
    static M: OnceLock<Mutex<Manager>> = OnceLock::new();
    M.get_or_init(Mutex::default)
}

fn lock() -> std::sync::MutexGuard<'static, Manager> {
    manager().lock().unwrap_or_else(|e| e.into_inner())
}

fn max_bots() -> usize {
    std::env::var("OMAR_BOTS_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000)
}

impl Manager {
    fn prune(&mut self) {
        self.bots.retain(|b| !b.task.is_finished());
        self.spawners.retain(|s| !s.task.is_finished());
    }
}
impl Report {
    fn notice(&mut self, line: String) {
        if self.notices.len() >= 128 {
            self.notices.pop_front();
            self.skipped += 1;
        }
        self.notices.push_back(line);
    }

    fn error(&mut self, e: String) {
        self.failed += 1;
        if self.errors.len() >= 8 {
            self.errors.pop_front();
        }
        self.errors.push_back(e);
    }
}
pub(super) fn bot_spawned(owner: &str, name: &str) {
    let mut manager = lock();
    let report = manager.reports.entry(owner.to_owned()).or_default();
    if report.spawned.len() < 10_000 {
        report.spawned.push(name.to_owned());
    }
    report.last_spawn = Some(std::time::Instant::now());
}

fn spawn_summary(report: &mut Report) -> Option<String> {
    let quiet = report.last_spawn?.elapsed() >= Duration::from_millis(1500);
    if !quiet || report.spawned.is_empty() {
        return None;
    }
    report.last_spawn = None;
    let names = std::mem::take(&mut report.spawned);
    Some(match names.as_slice() {
        [one] => format!("[{one}] §aв мире"),
        _ => format!("§aВ мире ещё {}: §7{}", chat_feed::count(names.len()), preview(&names)),
    })
}

fn preview(names: &[String]) -> String {
    const SHOWN: usize = 4;
    let mut s = names.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > SHOWN {
        s.push_str(&format!(" и ещё {}", names.len() - SHOWN));
    }
    s
}

fn bot_chat(owner: &str, name: &str, message: chat_feed::Text) {
    let plain = match &message {
        chat_feed::Text::Component(t) => crate::protocol::plain(t),
        chat_feed::Text::Legacy(s) => s.clone(),
    };
    if plain.trim().is_empty() {
        return;
    }
    tracing::info!("[{}] {}", name, plain.chars().take(1024).collect::<String>());
    if !settings::get(owner).show_chat {
        return;
    }
    chat_feed::received(owner, name, message, &bot_names(owner));
}

pub fn bot_names(owner: &str) -> Vec<String> {
    lock()
        .bots
        .iter()
        .filter(|b| b.owner == owner)
        .map(|b| b.name.clone())
        .collect()
}

pub fn take_notices(owner: &str) -> Vec<String> {
    let mut manager = lock();
    let Some(report) = manager.reports.get_mut(owner) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if report.skipped > 0 {
        lines.push(format!(
            "Пропущено сообщений ботов: {}",
            std::mem::take(&mut report.skipped)
        ));
    }
    lines.extend(spawn_summary(report));
    lines.extend(report.notices.drain(..report.notices.len().min(8)));
    lines
}

fn report_note(owner: &str, note: String) {
    lock().reports.entry(owner.into()).or_default().note = note;
}

fn used(m: &Manager, owner: Option<&str>) -> usize {
    m.bots
        .iter()
        .filter(|b| owner.is_none_or(|o| b.owner == o))
        .count()
        + m.spawners
            .iter()
            .filter(|s| owner.is_none_or(|o| s.owner == o))
            .map(|s| s.pending.load(Ordering::SeqCst))
            .sum::<usize>()
}

fn split_target(s: &str) -> Option<(String, u16)> {
    match s.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => Some((h.to_string(), p.parse().ok()?)),
        _ if !s.is_empty() && !s.contains(':') => Some((s.to_string(), 25565)),
        _ => None,
    }
}

pub fn handle_chat(
    line: &str,
    backend: Option<(&str, i32)>,
    owner: &str,
    accounts: &Arc<crate::accounts::Accounts>,
) -> Option<String> {
    let default_target = backend.map(|(target, _)| target);
    let mut args = line.split_whitespace();
    if !matches!(args.next()?, ".bots" | "bots" | "/bots") {
        return None;
    }
    Some(match args.next() {
        Some("chat") => {
            let remainder = line
                .trim_start()
                .split_once(char::is_whitespace)
                .map(|(_, tail)| tail.trim_start())
                .unwrap_or("");
            let text = remainder.strip_prefix("chat").unwrap_or("").trim_start();
            control::broadcast(text, default_target, owner)
        }
        Some("invclick") => {
            let slot = args.next().and_then(|v| v.parse::<i16>().ok());
            let button = args.next().map_or(Some(0), |v| v.parse::<u8>().ok());
            let mode = args.next().map_or(Some(0), |v| v.parse::<u8>().ok());
            match (slot, button, mode) {
                (Some(-999..=1023), Some(button @ 0..=40), Some(mode @ 0..=6)) => {
                    control::action(
                        control::Action::InventoryClick {
                            slot: slot.unwrap(),
                            button,
                            mode,
                        },
                        default_target,
                        owner,
                        "Клик инвентаря",
                    )
                }
                _ => "§7/bots invclick <слот> [кнопка: 0] [режим: 0]".into(),
            }
        }
        Some("hotbarclick") | Some("slot") => match args.next().and_then(|v| v.parse::<u8>().ok()) {
            Some(slot @ 0..=8) => control::action(
                control::Action::SelectSlot(slot),
                default_target,
                owner,
                "Выбор слота",
            ),
            _ => "§7/bots hotbarclick <0-8>".into(),
        },
        Some("invmirror") => match args.next() {
            Some("on") => control::mirror(true, default_target, owner),
            Some("off") => control::mirror(false, default_target, owner),
            _ => "§7/bots invmirror <on|off>".into(),
        },
        Some("offhand") => control::action(
            control::Action::SwapOffhand,
            default_target,
            owner,
            "Перенос во вторую руку",
        ),
        Some("use") => match args.next().unwrap_or("offhand") {
            "main" | "mainhand" => control::action(
                control::Action::UseItem(control::Hand::Main),
                default_target,
                owner,
                "Использование основной руки",
            ),
            "off" | "offhand" => control::action(
                control::Action::UseItem(control::Hand::Off),
                default_target,
                owner,
                "Использование второй руки",
            ),
            _ => "§7/bots use [main|offhand]".into(),
        },
        Some("swing") => match args.next().unwrap_or("main") {
            "main" | "mainhand" => control::action(
                control::Action::Swing(control::Hand::Main),
                default_target,
                owner,
                "Взмах основной рукой",
            ),
            "off" | "offhand" => control::action(
                control::Action::Swing(control::Hand::Off),
                default_target,
                owner,
                "Взмах второй рукой",
            ),
            _ => "§7/bots swing [main|offhand]".into(),
        },
        Some("attack") => match args.next().and_then(|v| v.parse::<i32>().ok()) {
            Some(id) if id >= 0 => control::action(
                control::Action::Attack(id),
                default_target,
                owner,
                "Атака",
            ),
            _ => "§7/bots attack <id сущности>".into(),
        },
        Some("interact") => match args.next().and_then(|v| v.parse::<i32>().ok()) {
            Some(id) if id >= 0 => control::action(
                control::Action::Interact(id),
                default_target,
                owner,
                "Взаимодействие",
            ),
            _ => "§7/bots interact <id сущности>".into(),
        },
        Some("drop" | "invdrop") => {
            let all = matches!(args.next(), Some("all" | "stack" | "стак"));
            control::action(
                control::Action::Drop(all),
                default_target,
                owner,
                if all { "Выброс стака" } else { "Выброс предмета" },
            )
        }
        Some("dropall" | "invdropall") => control::action(
            control::Action::DropAll,
            default_target,
            owner,
            "Выброс всего инвентаря",
        ),
        Some("windowclose" | "close") => control::action(
            control::Action::CloseWindow,
            default_target,
            owner,
            "Закрытие окна",
        ),
        Some("mirror") => match args.next() {
            Some("on") => control::mirror(true, default_target, owner),
            Some("off") => control::mirror(false, default_target, owner),
            _ => "§7/bots mirror <on|off>".into(),
        },
        Some("figure") => "§7Фигуры: подключись к серверу и введи /bots figure.".into(),
        Some("spin") => "§7Кружение: подключись к серверу и введи /bots spin [радиус].".into(),
        Some("move" | "goto") => {
            "§7Движение: подключись к серверу и введи /bots move <x> <y> <z>.".into()
        }
        Some("randommove" | "wander" | "roam") => {
            "§7Прогулка: подключись к серверу и введи /bots randommove.".into()
        }
        Some("map") => "§7Карты: подключись к серверу и введи /bots map.".into(),
        Some("connect") => {
            let count = args.next().and_then(|v| v.parse::<usize>().ok());
            let delay = args.next().and_then(|v| v.parse::<u64>().ok());
            let target = args.next().or(default_target).and_then(split_target);
            match (count, delay, target) {
                (Some(c), Some(d), Some((h, p))) if c > 0 => connect(c, d, h, p, backend, owner, accounts),
                (_, _, None) => {
                    "§cУкажи сервер: /bots connect <кол-во> <задержка_мс> <host:port>".into()
                }
                _ => "§7/bots connect <кол-во> <задержка_мс> [host:port]".into(),
            }
        }
        Some("stop" | "disconnect" | "kick") => stop(owner),
        Some("list") | None => list(owner),
        _ => "§7/bots connect | list | stop | chat | follow | spin | move | randommove | figure | attack | interact | drop | dropall | windowclose | invclick | hotbarclick | invmirror | mirror | offhand | use | swing | map".into(),
    })
}

fn connect(
    count: usize,
    delay_ms: u64,
    host: String,
    port: u16,
    backend: Option<(&str, i32)>,
    owner: &str,
    accounts: &Arc<crate::accounts::Accounts>,
) -> String {
    let limit = accounts.limit(owner);
    let mut m = lock();
    m.prune();
    let occupied = used(&m, Some(owner));
    let available = limit.saturating_sub(occupied);
    if count > available {
        return format!("§cЛимит тарифа: {limit} ботов. Доступно: {available}. /plans");
    }
    if count > max_bots().saturating_sub(used(&m, None)) {
        return "§cНедостаточно свободных слотов на прокси. Повтори позже.".into();
    }
    let pending = Arc::new(AtomicUsize::new(count));
    let session_protocol = session_protocol(backend, &host, port);
    let task = tokio::spawn(spawner(
        count,
        delay_ms,
        host.clone(),
        port,
        owner.into(),
        accounts.clone(),
        pending.clone(),
        session_protocol,
    ));
    m.spawners.push(Spawner {
        owner: owner.into(),
        pending,
        task,
    });
    format!("§7Запускаю {count} ботов на {host}:{port}, задержка {delay_ms} мс. Статус: /bots list")
}

const DEFAULT_PROTOCOL: i32 = 774;

fn session_protocol(backend: Option<(&str, i32)>, host: &str, port: u16) -> Option<i32> {
    let (target, protocol) = backend?;
    let (active_host, active_port) = split_target(target)?;
    (active_port == port && active_host.eq_ignore_ascii_case(host)).then_some(protocol)
}

pub fn mirror_click(payload: &[u8], target: &str, owner: &str) {
    control::mirror_click(payload, target, owner);
}

async fn spawner(
    count: usize,
    delay_ms: u64,
    host: String,
    port: u16,
    owner: String,
    accounts: Arc<crate::accounts::Accounts>,
    pending: Arc<AtomicUsize>,
    session_protocol: Option<i32>,
) {
    let batch_config = settings::get(&owner);
    let protocol = match batch_config.protocol.or(session_protocol) {
        Some(p) => p,
        None => match crate::versions::status(&host, port).await {
            Ok(status) if crate::versions::bots_supported(status.protocol) => status.protocol,
            Ok(status) => {
                report_note(
                    &owner,
                    format!(
                        "Версия сервера {} (протокол {}) пока не поддерживается ботами. Укажи /version",
                        status.name, status.protocol
                    ),
                );
                pending.store(0, Ordering::SeqCst);
                return;
            }
            Err(_) => DEFAULT_PROTOCOL,
        },
    };
    tracing::info!(owner = %owner, target = %format!("{host}:{port}"), protocol, count, manual = batch_config.protocol.is_some(), "боты: версия выбрана, запускаю");
    report_note(&owner, format!("{host}:{port}, протокол {protocol}"));
    let ghast_backend = ghast::Backend::for_protocol(protocol);
    for i in 0..count {
        let config = batch_config.clone();
        let name =
            match settings::nickname(&config.pattern, NEXT_NAME.fetch_add(1, Ordering::Relaxed)) {
                Ok(n) => n,
                Err(_) => {
                    report_note(&owner, "Некорректный шаблон ника".into());
                    return;
                }
            };
        {
            let limit = accounts.limit(&owner);
            let mut m = lock();
            m.prune();
            if m.bots.len() >= max_bots()
                || m.bots.iter().filter(|b| b.owner == owner).count() >= limit
            {
                return;
            }
            if m.bots.iter().any(|b| b.name.eq_ignore_ascii_case(&name)) {
                m.reports.entry(owner.clone()).or_default().note =
                    "Ник уже занят ботом. Для нескольких ботов используй {n} или {rand}.".into();
                return;
            }
            let follow: follow::Follow = Default::default();
            let follower = follow.clone();
            let (chat, chat_receiver) = tokio::sync::mpsc::channel(4);
            let (actions, action_receiver) = tokio::sync::mpsc::channel(16);
            let status = Arc::new(Mutex::new(BotStatus::Connecting));
            let (h, n, st) = (host.clone(), name.clone(), status.clone());
            let report_owner = owner.clone();
            let map_owner = owner.clone();
            let backend = ghast_backend.clone();
            let task = tokio::spawn(async move {
                let mut control = control::ClientControl {
                    spawned: false,
                    follow: follower,
                    chat: chat_receiver,
                    actions: action_receiver,
                    owner: map_owner,
                };
                let mut route = None;
                let mut reconnect = config.auto_reconnect.subscribe();
                loop {
                    control.spawned = false;
                    let started = std::time::Instant::now();
                    let result = match &backend {
                        Some(backend) => {
                            ghast::run(
                                n.clone(),
                                h.clone(),
                                port,
                                backend.clone(),
                                st.clone(),
                                &mut control,
                                config.clone(),
                                &mut route,
                            )
                            .await
                        }
                        None => {
                            client::run(
                                n.clone(),
                                h.clone(),
                                port,
                                protocol,
                                st.clone(),
                                &mut control,
                                config.clone(),
                                &mut route,
                            )
                            .await
                        }
                    };
                    let Err(error) = result else {
                        break;
                    };
                    let spawned = if control.spawned { "да" } else { "нет" };
                    let reason = crate::protocol::plain_text(&crate::ui::errors::describe(&error));
                    let line = format!(
                        "[{n}] {h}:{port}. Спавн: {spawned}. Время: {} с. {reason}",
                        started.elapsed().as_secs()
                    );
                    tracing::warn!("{line}");
                    {
                        let mut manager = lock();
                        let report = manager.reports.entry(report_owner.clone()).or_default();
                        report.error(line.clone());
                        report.notice(format!("[{n}] §c{}", short_reason(&reason)));
                    }
                    if !error.is::<ServerShutdown>() || !*reconnect.borrow_and_update() {
                        break;
                    }
                    *st.lock().unwrap_or_else(|e| e.into_inner()) = BotStatus::WaitingToReconnect;
                    let delay = 30 + (uuid::Uuid::new_v4().as_u128() % 16) as u64;
                    tracing::info!(bot=%n, seconds=delay, "бот: жду перезапуска сервера");
                    tokio::select! {
                        _ = reconnect.wait_for(|enabled| !enabled) => break,
                        _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                    }
                    if !*reconnect.borrow() {
                        break;
                    }
                    while control.chat.try_recv().is_ok() {}
                    while control.actions.try_recv().is_ok() {}
                    *st.lock().unwrap_or_else(|e| e.into_inner()) = BotStatus::Connecting;
                }
            });
            pending.fetch_sub(1, Ordering::SeqCst);
            m.bots.push(Bot {
                owner: owner.clone(),
                name,
                status,
                task,
                follow,
                chat,
                actions,
                server: format!("{host}:{port}"),
            });
        }
        if delay_ms > 0 && i + 1 < count {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }
}

pub fn stop(owner: &str) -> String {
    let mut m = lock();
    m.spawners.retain(|s| {
        if s.owner == owner {
            s.task.abort();
            false
        } else {
            true
        }
    });
    let before = m.bots.len();
    m.bots.retain(|b| {
        if b.owner == owner {
            b.task.abort();
            false
        } else {
            true
        }
    });
    m.reports.remove(owner);
    m.inventory_mirrors.retain(|(who, _)| who != owner);
    format!("§7Отключено ботов: {}", before - m.bots.len())
}

pub fn enforce_limit(owner: &str, limit: usize) {
    let mut m = lock();
    m.prune();
    if used(&m, Some(owner)) <= limit {
        return;
    }
    m.spawners.retain(|s| {
        if s.owner == owner {
            s.task.abort();
            false
        } else {
            true
        }
    });
    let mut kept = 0;
    m.bots.retain(|b| {
        if b.owner != owner {
            return true;
        }
        kept += 1;
        if kept > limit {
            b.task.abort();
            false
        } else {
            true
        }
    });
}

fn list(owner: &str) -> String {
    let mut m = lock();
    m.prune();
    let mut counts = [0usize; 4];
    for b in m.bots.iter().filter(|b| b.owner == owner) {
        let s = *b.status.lock().unwrap_or_else(|e| e.into_inner());
        counts[s as usize] += 1;
    }
    let failed = m.reports.get(owner).map_or(0, |r| r.failed);
    let mut out = format!(
        "§f§lБоты\n§7онлайн §a{} §8· §7входят §f{} §8· §7конфиг §f{}",
        counts[BotStatus::Online as usize],
        counts[BotStatus::Connecting as usize],
        counts[BotStatus::Configuring as usize],
    );
    out.push_str(&format!(
        "\n§7ждут перезапуска §f{} §8· §7ошибок {}{failed}",
        counts[BotStatus::WaitingToReconnect as usize],
        if failed == 0 { "§f" } else { "§c" },
    ));
    out.push_str(&format!(
        "\n§7слотов занято §f{} §8· §7чанков в кэше §f{}",
        used(&m, Some(owner)),
        world::World::total_chunks(),
    ));
    let report = m.reports.entry(owner.into()).or_default();
    if !report.note.is_empty() {
        out.push_str(&format!(
            "\n§7{}",
            crate::protocol::plain_text(&report.note)
        ));
    }
    for e in report.errors.iter().rev().take(3) {
        out.push_str(&format!("\n§c{e}"));
    }
    if let Some(first) = m.bots.iter().find(|b| b.owner == owner) {
        out.push_str(&format!("\n§7первый §f{}", first.name));
    }
    out.push_str(&format!("\n{}", proxy::summary()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bots_use_the_current_backend_wire_protocol() {
        let backend = Some(("Play.example:25565", 777));
        assert_eq!(session_protocol(backend, "play.example", 25565), Some(777));
        assert_eq!(session_protocol(backend, "other.example", 25565), None);
        assert_eq!(session_protocol(backend, "play.example", 25566), None);
        assert_eq!(session_protocol(None, "play.example", 25565), None);
    }

    #[tokio::test]
    async fn current_backend_login_skips_the_status_request() {
        use crate::protocol::{read_packet, read_string, read_varint};
        use bytes::Buf;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let target = address.to_string();
        let owner = crate::accounts::ADMIN;
        let path = std::env::temp_dir().join(format!("omar-session-{}.json", uuid::Uuid::new_v4()));
        let accounts = crate::accounts::Accounts::open(path.clone()).unwrap();
        accounts.bootstrap_admin("test-password").unwrap();
        settings::handle("settings proxy off", owner);
        let reply =
            handle_chat("/bots connect 1 0", Some((&target, 777)), owner, &accounts).unwrap();
        assert!(reply.contains("Запускаю"), "{reply}");
        let frame = tokio::time::timeout(Duration::from_secs(10), async {
            let (mut stream, _) = listener.accept().await.unwrap();
            read_packet(&mut stream, -1).await.unwrap()
        })
        .await
        .unwrap();
        stop(owner);
        settings::forget(owner);
        std::fs::remove_file(path).unwrap();
        let mut reader = std::io::Cursor::new(frame.as_ref());
        assert_eq!(read_varint(&mut reader).unwrap(), 0);
        assert_eq!(read_varint(&mut reader).unwrap(), 777);
        assert_eq!(read_string(&mut reader, 255).unwrap(), "127.0.0.1");
        assert_eq!(reader.get_u16(), address.port());
        assert_eq!(read_varint(&mut reader).unwrap(), 2);
    }

    #[tokio::test]
    async fn quota_reservations_owner_controls_and_downgrade() {
        let path = std::env::temp_dir().join(format!("omar-quota-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(
            &path,
            serde_json::json!({"accounts": {"quota_a": {
                "name":"Quota_A", "password_hash":"unused", "registration_ip":null,
                "admin":false, "plan":"FREE", "expires_at":null
            }}})
            .to_string(),
        )
        .unwrap();
        let accounts = crate::accounts::Accounts::open(path.clone()).unwrap();
        assert!(
            handle_chat("bots connect 301 0 localhost", None, "quota_a", &accounts)
                .unwrap()
                .contains("300")
        );
        {
            let mut m = lock();
            for owner in ["quota_a", "quota_b"] {
                m.spawners.push(Spawner {
                    owner: owner.into(),
                    pending: Arc::new(AtomicUsize::new(250)),
                    task: tokio::spawn(std::future::pending()),
                });
                for i in 0..3 {
                    m.bots.push(Bot {
                        owner: owner.into(),
                        name: format!("{owner}_{i}"),
                        server: "test:25565".into(),
                        status: Arc::new(Mutex::new(BotStatus::Online)),
                        follow: Default::default(),
                        chat: tokio::sync::mpsc::channel(1).0,
                        actions: tokio::sync::mpsc::channel(1).0,
                        task: tokio::spawn(std::future::pending()),
                    });
                }
            }
        }
        assert_eq!(
            counts("quota_a"),
            Counts {
                online: 3,
                total: 253
            }
        );
        {
            let m = lock();
            let bot = m.bots.iter().find(|b| b.owner == "quota_a").unwrap();
            *bot.status.lock().unwrap() = BotStatus::Configuring;
        }
        assert_eq!(
            counts("quota_a"),
            Counts {
                online: 2,
                total: 253
            }
        );
        assert_eq!(
            counts("quota_b"),
            Counts {
                online: 3,
                total: 253
            }
        );
        assert!(
            handle_chat("bots connect 48 0 localhost", None, "quota_a", &accounts)
                .unwrap()
                .contains("Доступно: 47")
        );
        let controller = follow::Controller::default();
        controller.command("bots follow", "test:25565", "quota_a");
        {
            let m = lock();
            assert!(m.bots.iter().filter(|b| b.owner == "quota_a").all(|b| b
                .follow
                .lock()
                .unwrap()
                .is_some()));
            assert!(m.bots.iter().filter(|b| b.owner == "quota_b").all(|b| b
                .follow
                .lock()
                .unwrap()
                .is_none()));
        }
        enforce_limit("quota_a", 2);
        assert_eq!(used(&lock(), Some("quota_a")), 2);
        assert_eq!(used(&lock(), Some("quota_b")), 253);
        stop("quota_a");
        assert_eq!(counts("quota_a"), Counts::default());
        assert_eq!(used(&lock(), Some("quota_a")), 0);
        assert_eq!(used(&lock(), Some("quota_b")), 253);
        stop("quota_b");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn parses_targets() {
        assert_eq!(
            split_target("1.2.3.4:20051"),
            Some(("1.2.3.4".into(), 20051))
        );
        assert_eq!(split_target("host"), Some(("host".into(), 25565)));
        assert_eq!(split_target(":1"), None);
        let accounts = crate::accounts::Accounts::open(
            std::env::temp_dir().join(format!("omar-bots-{}.json", uuid::Uuid::new_v4())),
        )
        .unwrap();
        assert!(handle_chat("hello", None, "test", &accounts).is_none());
        for prefix in [".bots", "/bots", "bots"] {
            assert!(
                handle_chat(&format!("{prefix} connect 5 0"), None, "test", &accounts)
                    .unwrap()
                    .contains("Укажи")
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_bots() {
        let accounts = crate::accounts::Accounts::open(
            std::env::temp_dir().join(format!("omar-live-{}.json", uuid::Uuid::new_v4())),
        )
        .unwrap();
        accounts.bootstrap_admin("test-password").unwrap();
        let target = std::env::var("OMAR_BOTS_LIVE").expect("OMAR_BOTS_LIVE");
        let n = std::env::var("OMAR_BOTS_N").unwrap_or_else(|_| "5".into());
        let cmd = format!(".bots connect {n} 100 {target}");
        println!(
            "{}",
            handle_chat(&cmd, None, crate::accounts::ADMIN, &accounts).unwrap()
        );
        for _ in 0..6 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            println!("{}\n---", list(crate::accounts::ADMIN));
        }
        println!("{}", stop(crate::accounts::ADMIN));
    }
}
