use anyhow::{bail, ensure, Context, Result};
use scrypt::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Scrypt,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const ADMIN: &str = "eralp1337";
pub const DEFAULT_PREFIX: &str = "$";
const REMEMBER_LOGIN_SECONDS: u64 = 8 * 60 * 60;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Plan {
    #[default]
    Free,
    Starter,
    Pro,
    Ultra,
}
impl Plan {
    pub const ALL: [Self; 4] = [Self::Free, Self::Starter, Self::Pro, Self::Ultra];
    pub fn color(self) -> &'static str {
        match self {
            Self::Free => "§7",
            Self::Starter => "§a",
            Self::Pro => "§b",
            Self::Ultra => "§e",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Free => "FREE",
            Self::Starter => "STARTER",
            Self::Pro => "PRO",
            Self::Ultra => "ULTRA",
        }
    }
    pub fn limit(self) -> usize {
        match self {
            Self::Free => 300,
            Self::Starter => 1500,
            Self::Pro => 3000,
            Self::Ultra => 5000,
        }
    }
    pub fn price(self) -> u32 {
        match self {
            Self::Free => 0,
            Self::Starter => 99,
            Self::Pro => 199,
            Self::Ultra => 349,
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s))
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn wrong_nickname(account: &str) -> String {
    format!(
        "§eС этого IP уже есть аккаунт §f{account}§e. Перезайди под ником §f{account}§e и введи /login <пароль>"
    )
}

pub fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v) => v.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        _ => ip,
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct RememberedLogin {
    ip: IpAddr,
    expires_at: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Account {
    name: String,
    password_hash: String,
    registration_ip: Option<IpAddr>,
    admin: bool,
    plan: Plan,
    expires_at: Option<u64>,
    #[serde(default)]
    remembered_login: Option<RememberedLogin>,
}
impl Account {
    fn plan(&self) -> Plan {
        if self.expires_at.is_some_and(|t| t <= now()) {
            Plan::Free
        } else {
            self.plan
        }
    }
    fn summary(&self) -> String {
        let plan = self.plan();
        let expires = self
            .expires_at
            .filter(|_| plan != Plan::Free)
            .map(|t| format!(" §8· §7ещё §f{} §7дн.", t.saturating_sub(now()).div_ceil(86400)))
            .unwrap_or_default();
        format!(
            "§f{} §8· {}{} §8· §f{} §7ботов{}{}",
            self.name,
            plan.color(),
            plan.name(),
            self.limit(),
            expires,
            if self.admin { " §8· §cадмин" } else { "" }
        )
    }
    fn limit(&self) -> usize {
        if self.admin {
            10_000
        } else {
            self.plan().limit()
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Database {
    accounts: HashMap<String, Account>,
    #[serde(default)]
    command_prefixes: HashMap<String, String>,
}
#[derive(Default)]
struct State {
    db: Database,
    sessions: HashSet<String>,
    attempts: HashMap<IpAddr, (Instant, u32)>,
}
pub struct Accounts {
    path: PathBuf,
    state: Mutex<State>,
    hashing: Arc<tokio::sync::Semaphore>,
}

impl Accounts {
    pub fn open(path: PathBuf) -> Result<Arc<Self>> {
        let db = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("Invalid account database")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Database::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Arc::new(Self {
            path,
            state: Mutex::new(State {
                db,
                ..State::default()
            }),
            hashing: Arc::new(tokio::sync::Semaphore::new(2)),
        }))
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn save(&self, db: &Database) -> Result<()> {
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        fs::create_dir_all(parent)?;
        let tmp = self.path.with_extension("json.tmp");
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }

        if tmp.exists() {
            fs::remove_file(&tmp)?;
        }
        let result = (|| -> Result<()> {
            let mut file = options.open(&tmp)?;
            file.write_all(&serde_json::to_vec_pretty(db)?)?;
            file.sync_all()?;
            fs::rename(&tmp, &self.path)?;
            fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    pub fn bootstrap_admin(&self, password: &str) -> Result<()> {
        validate_password(password)?;
        let hash = hash_password(password)?;
        let mut state = self.lock();
        ensure!(
            !state.db.accounts.contains_key(ADMIN),
            "Admin already exists; password not changed"
        );
        let mut db = state.db.clone();
        db.accounts.insert(
            ADMIN.into(),
            Account {
                name: ADMIN.into(),
                password_hash: hash,
                registration_ip: None,
                admin: true,
                plan: Plan::Ultra,
                expires_at: None,
                remembered_login: None,
            },
        );
        self.save(&db)?;
        state.db = db;
        Ok(())
    }
    pub fn limit(&self, owner: &str) -> usize {
        self.lock().db.accounts.get(owner).map_or(0, Account::limit)
    }
    pub fn limits(&self) -> Vec<(String, usize)> {
        self.lock()
            .db
            .accounts
            .iter()
            .map(|(k, a)| (k.clone(), a.limit()))
            .collect()
    }
    fn account_on_ip(state: &State, ip: IpAddr) -> Option<String> {
        let ip = canonical_ip(ip);
        state
            .db
            .accounts
            .values()
            .find(|a| a.registration_ip.map(canonical_ip) == Some(ip))
            .map(|a| a.name.clone())
    }
    fn blocking_account(&self, owner: &str, ip: IpAddr) -> Option<String> {
        let state = self.lock();
        if owner == ADMIN || state.db.accounts.contains_key(owner) {
            return None;
        }
        Self::account_on_ip(&state, ip)
    }
    fn prompt_command(&self, owner: &str, ip: IpAddr) -> String {
        if let Some(name) = self.blocking_account(owner, ip) {
            return format!("§eЗайди под ником §f{name}");
        }
        if self.lock().db.accounts.contains_key(owner) || owner == ADMIN {
            "§b/login §7<пароль>".into()
        } else {
            "§b/register §7<пароль> <повтор>".into()
        }
    }
    fn prompt(&self, owner: &str, ip: IpAddr) -> String {
        if let Some(name) = self.blocking_account(owner, ip) {
            return wrong_nickname(&name);
        }
        let command = self.prompt_command(owner, ip);
        if command.contains("login") {
            format!("§fВойди в аккаунт: {command} §8(/l)")
        } else {
            format!("§fСоздай аккаунт: {command} §8(/reg)")
        }
    }
    fn resume(&self, owner: &str, ip: IpAddr) -> bool {
        let mut state = self.lock();
        if state.sessions.contains(owner) {
            return false;
        }
        let valid = state
            .db
            .accounts
            .get(owner)
            .and_then(|account| account.remembered_login.as_ref())
            .is_some_and(|login| login.ip == canonical_ip(ip) && now() < login.expires_at);
        if valid {
            state.sessions.insert(owner.into());
        }
        valid
    }
    fn throttle(&self, ip: IpAddr) -> Result<()> {
        let mut state = self.lock();
        state
            .attempts
            .retain(|_, (t, _)| t.elapsed() < Duration::from_secs(60));
        let (_, count) = state.attempts.entry(ip).or_insert((Instant::now(), 0));
        ensure!(*count < 5, "Слишком много попыток. Подожди минуту.");
        *count += 1;
        Ok(())
    }
    async fn authenticate(
        self: &Arc<Self>,
        owner: &str,
        name: &str,
        ip: IpAddr,
        password: &str,
        register: bool,
    ) -> Result<()> {
        validate_password(password)?;
        self.throttle(ip)?;
        let existing = {
            let state = self.lock();
            ensure!(!state.sessions.contains(owner), "Этот аккаунт уже в сети.");
            if register {
                ensure!(
                    owner != ADMIN && !state.db.accounts.contains_key(owner),
                    "Аккаунт уже существует. Используй /login <пароль>."
                );
                if let Some(existing) = Self::account_on_ip(&state, ip) {
                    anyhow::bail!(wrong_nickname(&existing));
                }
                None
            } else {
                match state.db.accounts.get(owner) {
                    Some(account) => Some(account.password_hash.clone()),
                    None => match Self::account_on_ip(&state, ip) {
                        Some(existing) => anyhow::bail!(wrong_nickname(&existing)),
                        None => anyhow::bail!(
                            "У ника {name} нет аккаунта. Создай его: /register <пароль> <повтор>"
                        ),
                    },
                }
            }
        };
        let permit = self
            .hashing
            .clone()
            .try_acquire_owned()
            .context("Сервер проверяет пароли. Повтори через несколько секунд.")?;
        let password = password.to_owned();
        let hash = tokio::task::spawn_blocking(move || -> Result<Option<String>> {
            let _permit = permit;
            if let Some(hash) = existing {
                let parsed = PasswordHash::new(&hash)
                    .map_err(|_| anyhow::anyhow!("Ошибка хеша аккаунта"))?;
                ensure!(
                    Scrypt.verify_password(password.as_bytes(), &parsed).is_ok(),
                    "Неверный пароль."
                );
                Ok(None)
            } else {
                Ok(Some(hash_password(&password)?))
            }
        })
        .await??;
        let mut state = self.lock();
        ensure!(!state.sessions.contains(owner), "Этот аккаунт уже в сети.");
        let mut db = state.db.clone();
        if let Some(hash) = hash {
            ensure!(
                !state.db.accounts.contains_key(owner),
                "Аккаунт уже существует."
            );
            if let Some(existing) = Self::account_on_ip(&state, ip) {
                anyhow::bail!(wrong_nickname(&existing));
            }
            db.accounts.insert(
                owner.into(),
                Account {
                    name: name.into(),
                    password_hash: hash,
                    registration_ip: Some(ip),
                    admin: false,
                    plan: Plan::Free,
                    expires_at: None,
                    remembered_login: None,
                },
            );
        }
        db.accounts
            .get_mut(owner)
            .context("Аккаунт не найден")?
            .remembered_login = Some(RememberedLogin {
            ip: canonical_ip(ip),
            expires_at: now() + REMEMBER_LOGIN_SECONDS,
        });
        self.save(&db).context("Не удалось сохранить вход")?;
        state.db = db;
        state.sessions.insert(owner.into());

        Ok(())
    }
}
fn validate_password(password: &str) -> Result<()> {
    ensure!(
        (8..=64).contains(&password.len())
            && !password.chars().any(char::is_whitespace)
            && !password.chars().any(char::is_control),
        "Пароль: 8-64 байта без пробелов."
    );
    Ok(())
}
fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::encode_b64(uuid::Uuid::new_v4().as_bytes())
        .map_err(|_| anyhow::anyhow!("Salt generation failed"))?;
    Scrypt
        .hash_password(password.as_bytes(), &salt)
        .map(|p| p.to_string())
        .map_err(|_| anyhow::anyhow!("Password hashing failed"))
}

pub struct Session {
    pub accounts: Arc<Accounts>,
    pub owner: String,
    name: String,
    ip: IpAddr,
    pub authenticated: bool,
    started: Instant,
}
impl Session {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn new(accounts: Arc<Accounts>, name: &str, ip: IpAddr) -> Self {
        let owner = name.to_ascii_lowercase();
        let ip = canonical_ip(ip);
        let authenticated = accounts.resume(&owner, ip);
        Self {
            accounts,
            owner,
            name: name.into(),
            ip,
            authenticated,
            started: Instant::now(),
        }
    }
    pub fn prompt(&self) -> String {
        self.with_prefix(self.accounts.prompt(&self.owner, self.ip))
    }
    pub fn prompt_command(&self) -> String {
        self.with_prefix(self.accounts.prompt_command(&self.owner, self.ip))
    }
    fn with_prefix(&self, mut prompt: String) -> String {
        let prefix = self.command_prefix();
        if prefix != "/" {
            for command in ["register", "login", "reg", "l"] {
                prompt = prompt.replace(&format!("/{command}"), &format!("{prefix}{command}"));
            }
        }
        prompt
    }
    pub fn command_prefix(&self) -> String {
        self.accounts
            .lock()
            .db
            .command_prefixes
            .get(&self.owner)
            .cloned()
            .unwrap_or_else(|| DEFAULT_PREFIX.into())
    }
    pub fn chat_command<'a>(&self, message: &'a str) -> Option<&'a str> {
        let prefix = self.command_prefix();
        if prefix == "/" {
            return None;
        }
        let command = message.strip_prefix(&prefix)?;
        (!command.trim().is_empty()).then_some(command)
    }
    pub fn expired(&self) -> bool {
        !self.authenticated && self.started.elapsed() >= Duration::from_secs(120)
    }
    pub fn summary(&self) -> String {
        let account = self.accounts.lock().db.accounts.get(&self.owner).cloned();
        account.map_or_else(|| self.prompt(), |a| a.summary())
    }
    pub fn sidebar(&self) -> Option<(&'static str, usize)> {
        if !self.authenticated {
            return None;
        }
        self.accounts
            .lock()
            .db
            .accounts
            .get(&self.owner)
            .map(|account| (account.plan().name(), account.limit()))
    }
    pub fn is_admin(&self) -> bool {
        self.authenticated
            && self
                .accounts
                .lock()
                .db
                .accounts
                .get(&self.owner)
                .is_some_and(|a| a.admin)
    }
    pub fn tab_bots(&self) -> crate::bots::Quota {
        if self.authenticated {
            crate::bots::Quota {
                online: crate::bots::counts(&self.owner).online,
                limit: self.accounts.limit(&self.owner),
            }
        } else {
            Default::default()
        }
    }
    pub async fn authenticate_command(&mut self, command: &str) -> String {
        let args: Vec<_> = command.split_whitespace().collect();
        let result = match args.as_slice() {
            ["login" | "l", password] => {
                self.accounts
                    .authenticate(&self.owner, &self.name, self.ip, password, false)
                    .await
            }
            ["register" | "reg", password, repeat] if password == repeat => {
                self.accounts
                    .authenticate(&self.owner, &self.name, self.ip, password, true)
                    .await
            }
            ["register" | "reg", _, _] => Err(anyhow::anyhow!("Пароли не совпадают.")),
            _ => return self.prompt(),
        };
        match result {
            Ok(()) => {
                self.authenticated = true;
                "§aВход выполнен. §7Сохранён на 8 ч.".into()
            }
            Err(e) => format!("§c{e}"),
        }
    }
    pub fn account_command(&self, command: &str) -> Option<String> {
        let args: Vec<_> = command.split_whitespace().collect();
        match args.first().copied()? {
            "plans" => {
                let current = self.sidebar().map(|(plan, _)| plan);
                let mut lines = vec!["§f§lТарифы".to_owned()];
                lines.extend(Plan::ALL.into_iter().map(|p| {
                    format!(
                        "{}{} §8· §f{} §7ботов §8· §f{} §7₽/мес{}",
                        p.color(),
                        p.name(),
                        p.limit(),
                        p.price(),
                        if current == Some(p.name()) {
                            " §8· §aтекущий"
                        } else {
                            ""
                        }
                    )
                }));
                lines.push("§7Активация через dsc.gg/omarbots".into());
                Some(lines.join("\n"))
            }
            "prefix" => Some(
                self.prefix_command(&args)
                    .unwrap_or_else(|e| format!("§c{e}")),
            ),
            "plan" => Some(
                self.plan_command(&args)
                    .unwrap_or_else(|e| format!("§c{e}")),
            ),
            _ => None,
        }
    }
    fn prefix_command(&self, args: &[&str]) -> Result<String> {
        ensure!(self.authenticated, "Сначала войди в аккаунт.");
        let current = self.command_prefix();
        if args.len() == 1 {
            return Ok(format!(
                "§7Твой префикс: §b{current}\n§7Смена: §b{current}prefix §f<символ>"
            ));
        }
        ensure!(args.len() == 2, "Использование: {current}prefix <символ>");
        let prefix = args[1];
        ensure!(
            prefix.len() == 1 && prefix.as_bytes()[0].is_ascii_punctuation(),
            "Префикс: один символ пунктуации, например $, !, . или /."
        );
        let mut state = self.accounts.lock();
        let mut db = state.db.clone();
        if prefix == DEFAULT_PREFIX {
            db.command_prefixes.remove(&self.owner);
        } else {
            db.command_prefixes
                .insert(self.owner.clone(), prefix.into());
        }
        self.accounts
            .save(&db)
            .context("Не удалось сохранить префикс")?;
        state.db = db;
        Ok(format!(
            "§aПрефикс изменён на §b{prefix}§a. Пример: §b{prefix}help"
        ))
    }
    fn plan_command(&self, args: &[&str]) -> Result<String> {
        ensure!(self.authenticated, "Сначала войди в аккаунт.");
        if args.len() == 1 {
            return Ok(self.summary());
        }
        let mut state = self.accounts.lock();
        ensure!(
            state.db.accounts.get(&self.owner).is_some_and(|a| a.admin),
            "Команда доступна только администратору."
        );
        if let [_, "info", name] = args {
            return Ok(state
                .db
                .accounts
                .get(&name.to_ascii_lowercase())
                .context("Аккаунт не найден")?
                .summary());
        }
        if !(args.len() == 4 || args.len() == 5) || args[1] != "give" {
            bail!("/plan give <ник> <FREE|STARTER|PRO|ULTRA> [дней, по умолчанию 30] · /plan info <ник>");
        }
        let plan = Plan::parse(args[3]).context("Тариф: FREE, STARTER, PRO или ULTRA")?;
        let days = args
            .get(4)
            .map(|s| s.parse::<u64>())
            .transpose()
            .context("Дни: 1-3650")?
            .unwrap_or(30);
        ensure!((1..=3650).contains(&days), "Дни: 1-3650");
        let key = args[2].to_ascii_lowercase();
        let mut db = state.db.clone();
        let account = db
            .accounts
            .get_mut(&key)
            .context("Аккаунт не найден. Игрок должен сначала зарегистрироваться.")?;
        account.plan = plan;
        account.expires_at = (plan != Plan::Free).then(|| now() + days * 86400);
        let summary = account.summary();
        self.accounts
            .save(&db)
            .context("Не удалось сохранить тариф")?;
        state.db = db;
        drop(state);
        crate::bots::enforce_limit(&key, self.accounts.limit(&key));
        Ok(format!("§aТариф выдан.\n{summary}"))
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if self.authenticated {
            let mut state = self.accounts.lock();
            crate::bots::stop(&self.owner);
            crate::bots::settings::forget(&self.owner);
            state.sessions.remove(&self.owner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> (Self, Arc<Accounts>) {
            let dir = std::env::temp_dir().join(format!("omar-accounts-{}", uuid::Uuid::new_v4()));
            let accounts = Accounts::open(dir.join("accounts.json")).unwrap();
            (Self(dir), accounts)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn accounts_permissions_persistence_and_expiry() {
        let (_fixture, accounts) = Fixture::new();
        accounts.bootstrap_admin("admin-test-pass").unwrap();
        assert!(accounts.bootstrap_admin("different-pass").is_err());
        let mut admin = Session::new(accounts.clone(), "ERALP1337", "127.0.0.1".parse().unwrap());
        assert!(admin
            .authenticate_command("register attacker-pass attacker-pass")
            .await
            .contains("существует"));
        assert!(admin
            .authenticate_command("login wrong-password")
            .await
            .contains("Неверный"));
        assert!(!admin.authenticated);
        admin.authenticate_command("login admin-test-pass").await;
        assert!(admin.authenticated);
        let ip = "192.0.2.1".parse().unwrap();
        let mut alice = Session::new(accounts.clone(), "Alice", ip);
        assert!(alice
            .authenticate_command("register alice-pass mismatch")
            .await
            .contains("не совпадают"));
        alice
            .authenticate_command("register alice-pass alice-pass")
            .await;
        assert!(alice.authenticated);
        assert_eq!(accounts.limit("alice"), 300);
        assert_eq!(alice.command_prefix(), DEFAULT_PREFIX);
        assert_eq!(alice.chat_command("$plan"), None);
        assert!(alice
            .account_command("prefix money")
            .unwrap()
            .contains("один символ"));
        assert!(alice.account_command("prefix $").unwrap().contains("$help"));
        assert_eq!(alice.command_prefix(), "$");
        assert_eq!(alice.chat_command("$plan"), Some("plan"));
        assert_eq!(alice.chat_command("/plan"), None);
        assert_eq!(alice.chat_command("$"), None);
        assert_eq!(admin.command_prefix(), DEFAULT_PREFIX);
        assert!(alice
            .account_command("plan give alice ULTRA")
            .unwrap()
            .contains("администратору"));
        let mut another =
            Session::new(accounts.clone(), "Bob", "::ffff:192.0.2.1".parse().unwrap());
        assert!(another
            .authenticate_command("register other-pass other-pass")
            .await
            .contains("IP"));
        assert!(!another.authenticated);
        let mut duplicate = Session::new(accounts.clone(), "ALICE", "192.0.2.2".parse().unwrap());
        assert!(duplicate
            .authenticate_command("login alice-pass")
            .await
            .contains("уже в сети"));
        assert!(!duplicate.authenticated);
        assert!(admin
            .account_command("plan give Alice STARTER 7")
            .unwrap()
            .contains("выдан"));
        assert_eq!(accounts.limit("alice"), 1500);
        assert!(admin
            .account_command("plan give Alice UNKNOWN")
            .unwrap()
            .contains("Тариф"));
        assert!(admin
            .account_command("plan give Alice PRO 0")
            .unwrap()
            .contains("Дни"));
        let on_disk = fs::read_to_string(&accounts.path).unwrap();
        assert!(!on_disk.contains("alice-pass") && !on_disk.contains("admin-test-pass"));
        assert!(on_disk.contains("$scrypt$"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&accounts.path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let reopened = Accounts::open(accounts.path.clone()).unwrap();
        assert_eq!(reopened.limit("alice"), 1500);
        assert_eq!(
            reopened
                .lock()
                .db
                .command_prefixes
                .get("alice")
                .map(String::as_str),
            Some("$")
        );
        assert_eq!(reopened.lock().db.command_prefixes.get(ADMIN), None);
        assert_eq!(reopened.limit(ADMIN), 10_000);
        {
            let mut state = accounts.lock();
            state.db.accounts.get_mut("alice").unwrap().expires_at = Some(now() - 1);
        }
        assert_eq!(accounts.limit("alice"), 300);
        drop(alice);
        duplicate.authenticate_command("login alice-pass").await;
        assert!(duplicate.authenticated);
        assert_eq!(accounts.lock().db.accounts.len(), 2);
    }

    #[tokio::test]
    async fn simultaneous_registrations_share_one_ip_slot() {
        let (_fixture, accounts) = Fixture::new();
        let ip = "192.0.2.10".parse().unwrap();
        let (a, b) = tokio::join!(
            accounts.authenticate("racer_a", "Racer_A", ip, "race-password", true),
            accounts.authenticate("racer_b", "Racer_B", ip, "race-password", true),
        );
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(accounts.lock().db.accounts.len(), 1);
    }

    #[test]
    fn ip_throttle_and_corrupt_database_fail_closed() {
        let (fixture, accounts) = Fixture::new();
        let ip = "192.0.2.20".parse().unwrap();
        for _ in 0..5 {
            accounts.throttle(ip).unwrap();
        }
        assert!(accounts.throttle(ip).is_err());
        assert!(accounts.throttle("192.0.2.21".parse().unwrap()).is_ok());
        fs::create_dir_all(&fixture.0).unwrap();
        fs::write(&accounts.path, "corrupt").unwrap();
        assert!(Accounts::open(accounts.path.clone()).is_err());
    }

    #[tokio::test]
    async fn remembered_login_matches_account_ip_expiry_and_survives_restart() {
        let (_fixture, accounts) = Fixture::new();
        let ip = "192.0.2.30".parse().unwrap();
        let other_ip = "192.0.2.31".parse().unwrap();
        let mut first = Session::new(accounts.clone(), "Remembered", ip);
        assert!(!first.authenticated);
        let message = first
            .authenticate_command("register remember-pass remember-pass")
            .await;
        assert!(first.authenticated);
        assert!(!message.contains('\n') && !message.contains('—'));
        let expires_at = accounts.lock().db.accounts["remembered"]
            .remembered_login
            .as_ref()
            .unwrap()
            .expires_at;
        assert!(
            (now() + REMEMBER_LOGIN_SECONDS - 1..=now() + REMEMBER_LOGIN_SECONDS)
                .contains(&expires_at)
        );
        drop(first);

        let resumed = Session::new(
            accounts.clone(),
            "REMEMBERED",
            "::ffff:192.0.2.30".parse().unwrap(),
        );
        assert!(resumed.authenticated);
        assert_eq!(
            accounts.lock().db.accounts["remembered"]
                .remembered_login
                .as_ref()
                .unwrap()
                .expires_at,
            expires_at
        );
        assert!(!Session::new(accounts.clone(), "Remembered", ip).authenticated);
        assert!(!Session::new(accounts.clone(), "AnotherName", ip).authenticated);
        drop(resumed);

        let mut other = Session::new(accounts.clone(), "Remembered", other_ip);
        assert!(!other.authenticated);
        other.authenticate_command("login incorrect-pass").await;
        assert!(!other.authenticated);
        assert_eq!(
            accounts.lock().db.accounts["remembered"]
                .remembered_login
                .as_ref()
                .unwrap()
                .ip,
            ip
        );

        let reopened = Accounts::open(accounts.path.clone()).unwrap();
        let persisted = Session::new(reopened, "Remembered", ip);
        assert!(persisted.authenticated);
        drop(persisted);

        other.authenticate_command("login remember-pass").await;
        assert!(other.authenticated);
        drop(other);
        assert!(!Session::new(accounts.clone(), "Remembered", ip).authenticated);
        assert!(Session::new(accounts.clone(), "Remembered", other_ip).authenticated);
        {
            let mut state = accounts.lock();
            state
                .db
                .accounts
                .get_mut("remembered")
                .unwrap()
                .remembered_login
                .as_mut()
                .unwrap()
                .expires_at = now() - 1;
            accounts.save(&state.db).unwrap();
        }
        assert!(
            !Session::new(
                Accounts::open(accounts.path.clone()).unwrap(),
                "Remembered",
                other_ip
            )
            .authenticated
        );
    }
}
