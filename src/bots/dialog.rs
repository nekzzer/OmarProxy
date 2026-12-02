
use crate::protocol::{nbt::Tag, read_varint, write_string, write_varint};
use bytes::{BufMut, BytesMut};
use std::io::Cursor;

pub const MAX_ANSWERS: u8 = 8;

#[derive(Debug, PartialEq)]
pub enum Reply {
    Custom { id: String, payload: Option<Tag> },
    Command(String),
}

pub struct Credentials<'a> {
    pub password: &'a str,
    pub bot: &'a str,
    pub prefer_login: bool,
}

pub fn parse_show_dialog(body: &[u8], play: bool) -> Option<Tag> {
    let mut c = Cursor::new(body);
    if play && read_varint(&mut c).ok()? != 0 {
        return None;
    }
    crate::protocol::nbt::read(&mut c).ok().flatten()
}

pub fn custom_click(packet_id: i32, id: &str, payload: Option<&Tag>) -> BytesMut {
    let mut b = crate::protocol::packet(packet_id);
    b.extend_from_slice(&custom_click_body(id, payload));
    b
}

pub fn custom_click_body(id: &str, payload: Option<&Tag>) -> BytesMut {
    let mut b = BytesMut::new();
    write_string(&mut b, id);
    let mut nbt = BytesMut::new();
    match payload {
        Some(tag) => crate::protocol::nbt::write(&mut nbt, tag),
        None => nbt.put_u8(0),
    }
    write_varint(&mut b, nbt.len() as i32);
    b.extend_from_slice(&nbt);
    b
}

pub const fn ghast_play_ids(protocol: i32) -> Option<(i32, i32)> {
    match protocol {
        775 | 776 => Some((140, 68)),
        _ => None,
    }
}

fn get<'a>(tag: &'a Tag, key: &str) -> Option<&'a Tag> {
    match tag {
        Tag::Compound(fields) => fields
            .iter()
            .find(|(k, _)| k == key.as_bytes())
            .map(|(_, v)| v),
        _ => None,
    }
}

fn string(tag: Option<&Tag>) -> Option<String> {
    match tag? {
        Tag::String(s) => Some(
            ghast::protocol::nbt::decode_mutf8(s)
                .unwrap_or_else(|_| String::from_utf8_lossy(s).into_owned()),
        ),
        _ => None,
    }
}

fn kind(tag: &Tag) -> String {
    let t = string(get(tag, "type")).unwrap_or_default();
    t.strip_prefix("minecraft:").unwrap_or(&t).to_owned()
}

fn flag(tag: Option<&Tag>) -> Option<bool> {
    match tag? {
        Tag::Byte(v) => Some(*v != 0),
        _ => None,
    }
}

fn float(tag: Option<&Tag>) -> Option<f32> {
    match tag? {
        Tag::Float(v) => Some(f32::from_bits(*v)),
        Tag::Double(v) => Some(f64::from_bits(*v) as f32),
        Tag::Int(v) => Some(*v as f32),
        _ => None,
    }
}

fn text(tag: Option<&Tag>) -> String {
    tag.map(crate::protocol::plain).unwrap_or_default()
}

fn list(tag: Option<&Tag>) -> Vec<&Tag> {
    match tag {
        Some(Tag::List(_, items)) => items.iter().collect(),
        Some(other @ Tag::Compound(_)) => vec![other],
        _ => Vec::new(),
    }
}

struct Input {
    key: String,
    macro_value: String,
    payload: Tag,
}

fn inputs(dialog: &Tag, who: &Credentials) -> Vec<Input> {
    list(get(dialog, "inputs"))
        .into_iter()
        .filter_map(|input| {
            let key = string(get(input, "key"))?;
            let hint = format!("{key} {}", text(get(input, "label"))).to_lowercase();
            Some(match kind(input).as_str() {
                "text" => {
                    let max = match get(input, "max_length") {
                        Some(Tag::Int(n)) if *n > 0 => *n as usize,
                        _ => 32,
                    };
                    let value = if ["mail", "почт"].iter().any(|w| hint.contains(w)) {
                        format!("{}@gmail.com", who.bot.to_lowercase())
                    } else if ["nick", "name", "ник", "имя"].iter().any(|w| hint.contains(w))
                        && !hint.contains("pass")
                        && !hint.contains("парол")
                    {
                        who.bot.to_owned()
                    } else {
                        who.password.to_owned()
                    };
                    let value: String = value.chars().take(max).collect();
                    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
                    Input {
                        key,
                        macro_value: escaped,
                        payload: crate::ui::theme::s(&value),
                    }
                }
                "boolean" => Input {
                    macro_value: string(get(input, "on_true")).unwrap_or_else(|| "true".into()),
                    key,
                    payload: Tag::Byte(1),
                },
                "single_option" => {
                    let options = list(get(input, "options"));
                    let chosen = options
                        .iter()
                        .find(|o| flag(get(o, "initial")) == Some(true))
                        .or(options.first())?;
                    let id = string(get(chosen, "id"))?;
                    Input {
                        key,
                        payload: crate::ui::theme::s(&id),
                        macro_value: id,
                    }
                }
                "number_range" => {
                    let start = float(get(input, "start")).unwrap_or(0.0);
                    let end = float(get(input, "end")).unwrap_or(start);
                    let value =
                        float(get(input, "initial")).unwrap_or((start + end) / 2.0);
                    Input {
                        key,
                        macro_value: if value.fract() == 0.0 {
                            format!("{}", value as i64)
                        } else {
                            value.to_string()
                        },
                        payload: Tag::Float(value.to_bits()),
                    }
                }
                _ => return None,
            })
        })
        .collect()
}

const NEGATIVE: &[&str] = &[
    "cancel", "отмен", "quit", "выйти", "выход", "leave", "disconnect", "отключ", "forgot",
    "забыл", "recover", "восстанов", "reset", "сброс", "back", "назад", "decline", "отказ",
    "отклон", "close", "закрыть", "discord", "site", "сайт", "http",
];
const REGISTER: &[&str] = &["register", "регистр", "sign up", "signup", "create", "создать"];
const LOGIN: &[&str] = &["login", "log in", "войти", "вход", "авториз", "sign in", "signin"];
const POSITIVE: &[&str] = &[
    "submit", "confirm", "подтверд", "accept", "принять", "принима", "agree", "соглас", "continue",
    "продолж", "play", "играть", "ok", "готово", "done", "далее", "next", "отправ", "yes",
];

fn score(button: &Tag, who: &Credentials) -> Option<(i32, &'static str)> {
    let action = get(button, "action")?;
    let kind = match kind(action).as_str() {
        "dynamic/custom" => "dynamic/custom",
        "dynamic/run_command" => "dynamic/run_command",
        "custom" => "custom",
        "run_command" => "run_command",
        "show_dialog" => "show_dialog",
        _ => return None,
    };
    let words = format!(
        "{} {} {} {} {}",
        text(get(button, "label")),
        text(get(button, "tooltip")),
        string(get(action, "id")).unwrap_or_default(),
        string(get(action, "template")).unwrap_or_default(),
        string(get(action, "command")).unwrap_or_default(),
    )
    .to_lowercase();
    let has = |set: &[&str]| set.iter().any(|w| words.contains(w));
    if has(NEGATIVE) && !has(REGISTER) && !has(LOGIN) {
        return None;
    }
    let mut score = match kind {
        "dynamic/custom" | "dynamic/run_command" => 5,
        "custom" => 3,
        "run_command" => 2,
        _ => 1,
    };
    if has(REGISTER) {
        score += if who.prefer_login { 2 } else { 10 };
    } else if has(LOGIN) {
        score += if who.prefer_login { 10 } else { 6 };
    } else if has(POSITIVE) {
        score += 4;
    }
    Some((score, kind))
}

fn buttons(dialog: &Tag) -> Vec<&Tag> {
    match kind(dialog).as_str() {
        "notice" => list(get(dialog, "action")),
        "confirmation" => list(get(dialog, "yes")),
        "multi_action" => {
            let mut all = list(get(dialog, "actions"));
            all.extend(list(get(dialog, "exit_action")));
            all
        }
        _ => Vec::new(),
    }
}

pub fn answer(dialog: &Tag, who: &Credentials) -> Option<(Reply, bool)> {
    answer_depth(dialog, who, 0)
}

fn answer_depth(dialog: &Tag, who: &Credentials, depth: u8) -> Option<(Reply, bool)> {
    if depth > 4 {
        return None;
    }
    if kind(dialog) == "dialog_list" {
        return list(get(dialog, "dialogs"))
            .into_iter()
            .filter(|d| matches!(d, Tag::Compound(_)))
            .find_map(|d| answer_depth(d, who, depth + 1));
    }
    let buttons = buttons(dialog);
    let (button, kind) = buttons
        .iter()
        .filter_map(|b| score(b, who).map(|s| (b, s)))
        .max_by_key(|(_, (s, _))| *s)
        .map(|(b, (_, kind))| (*b, kind))?;
    let action = get(button, "action")?;
    let label = text(get(button, "label")).to_lowercase();
    let values = inputs(dialog, who);
    let registering = !who.prefer_login
        && (REGISTER.iter().any(|w| label.contains(w))
            || values.iter().filter(|v| matches!(v.payload, Tag::String(_))).count() >= 2);
    let reply = match kind {
        "dynamic/custom" => {
            let mut fields: Vec<(Vec<u8>, Tag)> = values
                .into_iter()
                .map(|v| (v.key.into_bytes(), v.payload))
                .collect();
            if let Some(Tag::Compound(extra)) = get(action, "additions") {
                fields.extend(extra.iter().cloned());
            }
            Reply::Custom {
                id: string(get(action, "id"))?,
                payload: Some(Tag::Compound(fields)),
            }
        }
        "dynamic/run_command" => {
            let mut command = string(get(action, "template"))?;
            for v in &values {
                command = command.replace(&format!("$({})", v.key), &v.macro_value);
            }
            Reply::Command(command.trim_start_matches('/').to_owned())
        }
        "custom" => Reply::Custom {
            id: string(get(action, "id"))?,
            payload: get(action, "payload").cloned(),
        },
        "run_command" => {
            Reply::Command(string(get(action, "command"))?.trim_start_matches('/').to_owned())
        }
        _ => return answer_depth(get(action, "dialog")?, who, depth + 1),
    };
    Some((reply, registering))
}

#[derive(Default)]
pub struct Tracker {
    answered: u8,
    tried_register: bool,
}

impl Tracker {
    pub fn handle(&mut self, dialog: &Tag, password: &str, bot: &str) -> Option<Reply> {
        if self.answered >= MAX_ANSWERS {
            return None;
        }
        let who = Credentials {
            password,
            bot,
            prefer_login: self.tried_register,
        };
        let (reply, registering) = answer(dialog, &who)?;
        self.answered += 1;
        self.tried_register |= registering;
        tracing::info!(bot, ?reply, "бот: ответил на диалог сервера");
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::{compound, s};

    fn auth_dialog() -> Tag {
        compound(vec![
            ("type", s("minecraft:multi_action")),
            ("title", s("Регистрация")),
            (
                "inputs",
                Tag::List(
                    10,
                    vec![
                        compound(vec![
                            ("type", s("minecraft:text")),
                            ("key", s("password")),
                            ("label", s("Пароль")),
                        ]),
                        compound(vec![
                            ("type", s("minecraft:text")),
                            ("key", s("confirm")),
                            ("label", s("Повтор пароля")),
                        ]),
                        compound(vec![
                            ("type", s("minecraft:boolean")),
                            ("key", s("rules")),
                            ("label", s("Я согласен с правилами")),
                        ]),
                    ],
                ),
            ),
            (
                "actions",
                Tag::List(
                    10,
                    vec![
                        compound(vec![
                            ("label", s("Забыли пароль?")),
                            (
                                "action",
                                compound(vec![
                                    ("type", s("dynamic/custom")),
                                    ("id", s("authme:forgot")),
                                ]),
                            ),
                        ]),
                        compound(vec![
                            ("label", s("Зарегистрироваться")),
                            (
                                "action",
                                compound(vec![
                                    ("type", s("minecraft:dynamic/custom")),
                                    ("id", s("authme:register")),
                                    ("additions", compound(vec![("v", Tag::Int(1))])),
                                ]),
                            ),
                        ]),
                    ],
                ),
            ),
            (
                "exit_action",
                compound(vec![
                    ("label", s("Выйти")),
                    (
                        "action",
                        compound(vec![("type", s("run_command")), ("command", s("/quit"))]),
                    ),
                ]),
            ),
        ])
    }

    #[test]
    fn fills_register_dialog() {
        let mut t = Tracker::default();
        let reply = t.handle(&auth_dialog(), "secret123", "Bot_1").unwrap();
        let Reply::Custom { id, payload: Some(Tag::Compound(f)) } = reply else {
            panic!("{reply:?}");
        };
        assert_eq!(id, "authme:register");
        let keys: Vec<_> = f.iter().map(|(k, _)| String::from_utf8_lossy(k).into_owned()).collect();
        assert_eq!(keys, ["password", "confirm", "rules", "v"]);
        assert_eq!(f[0].1, s("secret123"));
        assert_eq!(f[2].1, Tag::Byte(1));
        assert!(t.tried_register);
    }

    #[test]
    fn command_template_and_play_holder() {
        let dialog = compound(vec![
            ("type", s("notice")),
            (
                "inputs",
                Tag::List(
                    10,
                    vec![compound(vec![
                        ("type", s("text")),
                        ("key", s("pass")),
                        ("label", s("Password")),
                    ])],
                ),
            ),
            (
                "action",
                compound(vec![
                    ("label", s("Login")),
                    (
                        "action",
                        compound(vec![
                            ("type", s("dynamic/run_command")),
                            ("template", s("/login $(pass)")),
                        ]),
                    ),
                ]),
            ),
        ]);
        let mut body = BytesMut::new();
        write_varint(&mut body, 0);
        crate::protocol::nbt::write(&mut body, &dialog);
        let parsed = parse_show_dialog(&body, true).unwrap();
        let mut t = Tracker::default();
        assert_eq!(
            t.handle(&parsed, "pw", "B"),
            Some(Reply::Command("login pw".into()))
        );
    }

    #[test]
    fn ghast_ids_match_tables() {
        use pumbo_protocol::{Direction, Phase, ProtocolVersion};
        for v in [775, 776] {
            let t = pumbo_data::tables(ProtocolVersion(v)).unwrap();
            let show = t.packet_id(Phase::Play, Direction::Clientbound, "show_dialog").unwrap();
            let click = t
                .packet_id(Phase::Play, Direction::Serverbound, "custom_click_action")
                .unwrap();
            assert_eq!(ghast_play_ids(v), Some((show, click)));
        }
    }

    #[test]
    fn click_packet_is_length_prefixed() {
        let p = custom_click(8, "a:b", None);
        assert_eq!(&p[..], &[8, 3, b'a', b':', b'b', 1, 0]);
    }
}
