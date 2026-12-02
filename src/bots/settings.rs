use crate::protocol::{
    nbt::{self, Tag},
    *,
};
use bytes::BytesMut;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};
#[derive(Clone)]
pub struct Settings {
    pub pattern: String,
    pub password: String,
    pub auto_register: bool,
    pub auto_reconnect: tokio::sync::watch::Sender<bool>,
    pub use_proxy: bool,
    pub protocol: Option<i32>,
    pub show_chat: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            pattern: "P{rand}".into(),
            password: uuid::Uuid::new_v4().simple().to_string()[..12].to_owned(),
            auto_register: false,
            auto_reconnect: tokio::sync::watch::channel(false).0,
            use_proxy: true,
            protocol: None,
            show_chat: false,
        }
    }
}
fn store() -> &'static Mutex<HashMap<String, Settings>> {
    static S: OnceLock<Mutex<HashMap<String, Settings>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
pub fn get(owner: &str) -> Settings {
    store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(owner.into())
        .or_default()
        .clone()
}
pub fn forget(owner: &str) {
    store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(owner);
}
pub fn set_protocol(owner: &str, protocol: Option<i32>) {
    store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(owner.into())
        .or_default()
        .protocol = protocol;
}
pub fn nickname(pattern: &str, number: u64) -> anyhow::Result<String> {
    let random = uuid::Uuid::new_v4().simple().to_string();
    let base = pattern.replace("{n}", &number.to_string());
    let fixed = base.replace("{rand}", "");
    anyhow::ensure!(
        fixed.len() < 16 || !base.contains("{rand}"),
        "Нет места для случайной части"
    );
    let room = 16usize.saturating_sub(fixed.len());
    let name = base.replace("{rand}", &random[..room.min(15)]);
    anyhow::ensure!(
        !name.is_empty()
            && name.len() <= 16
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
        "Ник: 1-16 символов A-Z, 0-9, _"
    );
    Ok(name)
}
pub fn dialog(owner: &str) -> BytesMut {
    use crate::ui::theme::*;
    let current = get(owner);
    let (proxy, proxy_color) = if current.use_proxy {
        ("через SOCKS", TEXT)
    } else {
        ("напрямую", TEXT)
    };
    let switch = |on: bool| if on { ("включена", SUCCESS) } else { ("выключена", MUTED) };
    let (auth, auth_color) = switch(current.auto_register);
    let auto_reconnect = *current.auto_reconnect.borrow();
    let (reconnect, reconnect_color) = switch(auto_reconnect);
    let tag = compound(vec![
        ("type", s("minecraft:multi_action")),
        ("title", title("Настройки ботов")),
        ("external_title", title("Настройки ботов")),
        ("pause", Tag::Byte(0)),
        ("columns", Tag::Int(2)),
        (
            "body",
            Tag::List(
                10,
                vec![
                    row("Подключение", proxy, proxy_color),
                    row("Авторегистрация", auth, auth_color),
                    row("Автореконнект", reconnect, reconnect_color),
                    row("Чат ботов", if current.show_chat { "виден" } else { "скрыт" }, if current.show_chat { SUCCESS } else { MUTED }),
                    gap(),
                    line(join(vec![
                        text("В шаблоне ника ", QUIET),
                        text("{n}", ACCENT),
                        text(" номер, ", QUIET),
                        text("{rand}", ACCENT),
                        text(" случайная часть", QUIET),
                    ])),
                ],
            ),
        ),
        (
            "inputs",
            Tag::List(
                10,
                vec![
                    input("pattern", "Шаблон ника", &current.pattern, 64),
                ],
            ),
        ),
        (
            "actions",
            Tag::List(
                10,
                vec![
                    tip(
                        primary("Сохранить шаблон"),
                        "settings pattern $(pattern)",
                        HALF,
                        "Применить шаблон из поля",
                    ),
                    tip(
                        label(if current.show_chat { "Скрыть чат ботов" } else { "Показать чат ботов" }),
                        if current.show_chat { "settings chat off" } else { "settings chat on" },
                        HALF,
                        "Сообщения, которые видят боты. Повторы скрываются",
                    ),
                    if current.auto_register {
                        tip(
                            label("Выключить авторег"),
                            "settings auth off",
                            HALF,
                            "Боты не будут вводить /register и /login",
                        )
                    } else {
                        tip(
                            label("Включить авторег"),
                            "settings auth on",
                            HALF,
                            "Боты сами пройдут /register и /login со случайным паролем",
                        )
                    },
                    tip(
                        label(if auto_reconnect {
                            "Выключить реконнект"
                        } else {
                            "Включить реконнект"
                        }),
                        if auto_reconnect {
                            "settings reconnect off"
                        } else {
                            "settings reconnect on"
                        },
                        HALF,
                        "Повторный вход после остановки сервера",
                    ),
                    if current.use_proxy {
                        tip(
                            label("Подключать напрямую"),
                            "settings proxy off",
                            HALF,
                            "Боты пойдут с IP прокси, без SOCKS",
                        )
                    } else {
                        tip(
                            label("Подключать через SOCKS"),
                            "settings proxy on",
                            HALF,
                            "Каждый бот через публичный SOCKS",
                        )
                    },
                    tip(
                        label("Обновить SOCKS"),
                        "settings proxy refresh",
                        HALF,
                        "Скачать свежие списки прокси",
                    ),
                    tip(label("Статус ботов"), "bots list", HALF, "Кто онлайн и пул SOCKS"),
                ],
            ),
        ),
        ("exit_action", back()),
    ]);
    let mut out = packet(0x8a);
    write_varint(&mut out, 0);
    nbt::write(&mut out, &tag);
    out
}
pub fn handle(cmd: &str, owner: &str) -> Option<BytesMut> {
    let mut a = cmd.split_whitespace();
    if a.next()? != "settings" {
        return None;
    }
    let Some(action) = a.next() else {
        return Some(dialog(owner));
    };
    let value = a.next().unwrap_or("");
    if action == "proxy" && value == "status" {
        return Some(crate::packet_handler::chat(&super::proxy::summary()));
    }
    let mut store = store().lock().unwrap_or_else(|e| e.into_inner());
    let st = store.entry(owner.into()).or_default();
    let message = match action {
        "proxy" if value == "on" => {
            st.use_proxy = true;
            "§aНовые боты: через SOCKS"
        }
        "proxy" if value == "off" => {
            st.use_proxy = false;
            "§7Новые боты: напрямую"
        }
        "proxy" if value == "refresh" => {
            let owner = owner.to_owned();
            tokio::spawn(async move {
                match super::proxy::refresh().await {
                    Ok(n) => super::report_note(&owner, format!("SOCKS-адресов: {n}")),
                    Err(_) => super::report_note(&owner, "§cSOCKS-списки недоступны".into()),
                }
            });
            "§7Обновляю списки, итог: /bots list"
        }
        "pattern" if a.next().is_none() && nickname(value, 1).is_ok() => {
            st.pattern = value.into();
            "§aШаблон ника сохранён"
        }
        "chat" if value == "on" => {
            st.show_chat = true;
            "§aЧат ботов виден. Повторы скрываются."
        }
        "chat" if value == "off" => {
            st.show_chat = false;
            "§7Чат ботов скрыт."
        }
        "reconnect" if value == "on" => {
            st.auto_reconnect.send_replace(true);
            "§aАвтореконнект после остановки сервера включён."
        }
        "reconnect" if value == "off" => {
            st.auto_reconnect.send_replace(false);
            "§7Автореконнект выключен."
        }
        "auth" if value == "off" => {
            st.auto_register = false;
            "§7Авторегистрация: выкл"
        }
        "auth" if value == "on" => {
            st.auto_register = true;
            "§aАвторегистрация: вкл (/register, /login)"
        }
        "pattern" => "§cШаблон: 1-16 символов A-Z, 0-9, _ и {n} или {rand}",
        _ => "§cНеизвестная настройка. Открой /settings",
    };
    Some(crate::packet_handler::chat(message))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol;
    #[test]
    fn patterns() {
        assert_eq!(nickname("Bot_{n}", 12).unwrap(), "Bot_12");
        assert_eq!(nickname("P{rand}", 1).unwrap().len(), 16);
        assert!(nickname("bad name", 1).is_err());
        assert!(nickname("abcdefghijklmnopq", 1).is_err());
    }
    #[test]
    fn settings_belong_to_one_account() {
        handle("settings pattern Alice_{n}", "settings_alice");
        handle("settings chat on", "settings_alice");
        assert_eq!(get("settings_alice").pattern, "Alice_{n}");
        assert!(get("settings_alice").show_chat);
        assert!(!get("settings_bob").show_chat);
        assert_ne!(get("settings_alice").password, get("settings_bob").password);
        assert_eq!(get("settings_bob").pattern, Settings::default().pattern);
        forget("settings_alice");
        forget("settings_bob");
    }
    #[test]
    fn dialog_nbt() {
        let p = dialog("test");
        let mut r = std::io::Cursor::new(p.as_ref());
        assert_eq!(protocol::read_varint(&mut r).unwrap(), 0x8a);
        assert_eq!(protocol::read_varint(&mut r).unwrap(), 0);
        assert!(nbt::read(&mut r).unwrap().is_some());
        assert_eq!(r.position() as usize, p.len());
    }
}
