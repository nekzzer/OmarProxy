use anyhow::{ensure, Result};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

pub struct ChatJob {
    pub text: Arc<str>,
    pub send_at: Instant,
    pub expires_at: Instant,
}
pub struct ClientControl {
    pub spawned: bool,
    pub follow: super::follow::Follow,
    pub chat: mpsc::Receiver<ChatJob>,
    pub actions: mpsc::Receiver<Action>,
    pub owner: String,
}

impl ClientControl {
    pub fn spawn(&mut self, name: &str) {
        if !self.spawned {
            self.spawned = true;
            tracing::debug!(bot = name, "бот появился в мире");
            super::bot_spawned(&self.owner, name);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Main,
    Off,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SelectSlot(u8),
    SwapOffhand,
    UseItem(Hand),
    Swing(Hand),
    InventoryClick { slot: i16, button: u8, mode: u8 },
    MirrorClick(Arc<[u8]>),
    Attack(i32),
    Interact(i32),
    Drop(bool),
    DropAll,
    CloseWindow,
}

pub fn action(action: Action, target: Option<&str>, owner: &str, label: &str) -> String {
    let Some(target) = target else {
        return "§7Сначала подключись к серверу через /connect.".into();
    };
    let mut m = super::lock();
    m.prune();
    let mut queued = 0u32;
    let mut busy = 0u32;
    for bot in m.bots.iter().filter(|b| {
        b.owner == owner
            && b.server == target
            && *b.status.lock().unwrap_or_else(|e| e.into_inner()) == super::BotStatus::Online
    }) {
        if bot.actions.try_send(action.clone()).is_ok() {
            queued += 1;
        } else {
            busy += 1;
        }
    }
    if queued == 0 {
        return if busy > 0 {
            "§7Очереди действий заняты. Повтори позже."
        } else {
            "§7На этом сервере нет твоих ботов онлайн."
        }
        .into();
    }
    format!(
        "§a{label}: {queued}.{}",
        if busy > 0 {
            format!(" §7Очередь занята: {busy}.")
        } else {
            String::new()
        }
    )
}
pub fn mirror(enabled: bool, target: Option<&str>, owner: &str) -> String {
    let Some(target) = target else {
        return "§7Сначала подключись к серверу через /connect.".into();
    };
    let mut m = super::lock();
    let key = (owner.to_owned(), target.to_owned());
    if enabled {
        m.inventory_mirrors.insert(key);
    } else {
        m.inventory_mirrors.remove(&key);
    }
    if enabled {
        "§aПовтор кликов инвентаря включён. /bots invmirror off: выключить."
    } else {
        "§7Повтор кликов инвентаря выключен."
    }
    .into()
}

pub fn mirror_click(payload: &[u8], target: &str, owner: &str) {
    let mut m = super::lock();
    if !m
        .inventory_mirrors
        .contains(&(owner.to_owned(), target.to_owned()))
    {
        return;
    }
    m.prune();
    let payload: Arc<[u8]> = payload.into();
    for bot in m.bots.iter().filter(|b| {
        b.owner == owner
            && b.server == target
            && *b.status.lock().unwrap_or_else(|e| e.into_inner()) == super::BotStatus::Online
    }) {
        let _ = bot.actions.try_send(Action::MirrorClick(payload.clone()));
    }
}

pub fn validate_chat(text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty() && text.strip_prefix('/').is_none_or(|s| !s.trim().is_empty()),
        "Укажи текст или команду: /bots chat <текст>"
    );
    ensure!(
        text.encode_utf16().count() <= 256 && !text.chars().any(|c| c.is_control() || c == '§'),
        "Текст: до 256 символов, без переносов и управляющих символов."
    );
    Ok(())
}
pub fn broadcast(text: &str, target: Option<&str>, owner: &str) -> String {
    if let Err(e) = validate_chat(text) {
        return format!("§c{e}");
    }
    let Some(target) = target else {
        return "§7Сначала подключись к серверу через /connect.".into();
    };
    let mut m = super::lock();
    m.prune();
    let now = Instant::now();
    let text: Arc<str> = text.into();
    let mut queued = 0u32;
    let mut busy = 0;
    for bot in m.bots.iter().filter(|b| {
        b.owner == owner
            && b.server == target
            && *b.status.lock().unwrap_or_else(|e| e.into_inner()) == super::BotStatus::Online
    }) {
        let job = ChatJob {
            text: text.clone(),
            send_at: now,
            expires_at: now + Duration::from_secs(5),
        };
        if bot.chat.try_send(job).is_ok() {
            queued += 1;
        } else {
            busy += 1;
        }
    }
    if queued == 0 {
        return if busy > 0 {
            "§7Очереди заняты. Повтори позже."
        } else {
            "§7На этом сервере нет твоих ботов онлайн."
        }
        .into();
    }
    format!(
        "§aВ очереди: {queued}. §7Каждый бот отправит сообщение один раз.{}",
        if busy > 0 {
            format!(" Занятых очередей: {busy}.")
        } else {
            String::new()
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_message() {
        assert!(validate_chat("Привет  всем").is_ok());
        assert!(validate_chat("/help").is_ok());
        assert!(validate_chat("//wand").is_ok());
        for s in ["", "   ", "/", "hello\nworld", "§cmessage"] {
            assert!(validate_chat(s).is_err());
        }
        assert!(validate_chat(&"😀".repeat(128)).is_ok());
        assert!(validate_chat(&"😀".repeat(129)).is_err());
    }
    #[tokio::test]
    async fn messages_are_owner_and_server_scoped_one_shot_and_bounded() {
        let target = "public.example:25565";
        let mut receivers = Vec::new();
        {
            let mut m = super::super::lock();
            for (owner, server, status) in [
                ("chat_a", target, super::super::BotStatus::Online),
                ("chat_b", target, super::super::BotStatus::Online),
                (
                    "chat_a",
                    "public.example:23457",
                    super::super::BotStatus::Online,
                ),
                ("chat_a", target, super::super::BotStatus::Configuring),
            ] {
                let (chat, receiver) = mpsc::channel(1);
                receivers.push(receiver);
                m.bots.push(super::super::Bot {
                    owner: owner.into(),
                    server: server.into(),
                    name: format!("test_{}", receivers.len()),
                    follow: Default::default(),
                    status: Arc::new(std::sync::Mutex::new(status)),
                    chat,
                    actions: mpsc::channel(1).0,
                    task: tokio::spawn(std::future::pending()),
                });
            }
        }
        let accounts = crate::accounts::Accounts::open(
            std::env::temp_dir().join(format!("omar-chat-{}.json", uuid::Uuid::new_v4())),
        )
        .unwrap();
        assert!(super::super::handle_chat(
            "  /bots   chat   Привет  всем",
            Some((target, 774)),
            "chat_a",
            &accounts
        )
        .unwrap()
        .contains("В очереди: 1"));
        assert!(broadcast("again", Some(target), "chat_a").contains("Очереди заняты"));
        let job = receivers[0].try_recv().unwrap();
        assert_eq!(&*job.text, "Привет  всем");
        assert!(job.expires_at > job.send_at);
        for receiver in &mut receivers {
            assert!(receiver.try_recv().is_err());
        }
        super::super::stop("chat_a");
        super::super::stop("chat_b");
    }

    #[tokio::test]
    async fn inventory_commands_and_mirror_are_scoped_and_queued() {
        let owner = "inventory_test";
        let target = "inventory.example:25565";
        let (actions, mut receiver) = mpsc::channel(8);
        let (chat, _chat_receiver) = mpsc::channel(1);
        super::super::lock().bots.push(super::super::Bot {
            owner: owner.into(),
            server: target.into(),
            name: "inventory_test_bot".into(),
            follow: Default::default(),
            status: Arc::new(std::sync::Mutex::new(super::super::BotStatus::Online)),
            chat,
            actions,
            task: tokio::spawn(std::future::pending()),
        });
        let accounts = crate::accounts::Accounts::open(
            std::env::temp_dir().join(format!("omar-inventory-{}.json", uuid::Uuid::new_v4())),
        )
        .unwrap();
        assert!(super::super::handle_chat(
            "/bots invclick 12 1 0",
            Some((target, 774)),
            owner,
            &accounts
        )
        .unwrap()
        .contains("Клик инвентаря: 1"));
        assert_eq!(
            receiver.try_recv().unwrap(),
            Action::InventoryClick {
                slot: 12,
                button: 1,
                mode: 0
            }
        );
        super::super::handle_chat("/bots hotbarclick 4", Some((target, 774)), owner, &accounts);
        assert_eq!(receiver.try_recv().unwrap(), Action::SelectSlot(4));
        super::super::handle_chat("/bots invmirror on", Some((target, 774)), owner, &accounts);
        mirror_click(&[0, 0, 0, 12, 0, 0, 0, 0], target, owner);
        assert_eq!(
            receiver.try_recv().unwrap(),
            Action::MirrorClick(Arc::from(&[0, 0, 0, 12, 0, 0, 0, 0][..]))
        );
        mirror_click(&[1], "other.example:25565", owner);
        super::super::handle_chat("/bots invmirror off", Some((target, 774)), owner, &accounts);
        mirror_click(&[1], target, owner);
        assert!(receiver.try_recv().is_err());
        super::super::stop(owner);
    }
}
