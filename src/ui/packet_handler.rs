use super::theme::{self, brand, join, DISCORD, ERROR, MUTED, QUIET, SUCCESS, TEXT, WARNING};
use crate::protocol::*;
use bytes::{BufMut, BytesMut};

const RAIL: &str = "▎ ";

fn rail(color: &str, first: bool) -> nbt::Tag {
    theme::text(&format!("{}{RAIL}", if first { "" } else { "\n" }), color)
}

fn railed(color: &str, lines: Vec<Vec<nbt::Tag>>) -> nbt::Tag {
    let mut parts = Vec::new();
    for (i, line) in lines.into_iter().enumerate() {
        parts.push(rail(color, i == 0));
        parts.extend(line);
    }
    join(parts)
}

fn trailing_codes(line: &str) -> String {
    let mut codes = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            if let Some(code) = chars.next() {
                codes.push('§');
                codes.push(code);
            }
        }
    }
    codes
}

pub fn message(s: &str) -> nbt::Tag {
    let mark = match s.strip_prefix('§').and_then(|rest| rest.chars().next()) {
        Some('c' | '4') => ERROR,
        Some('a' | '2') => SUCCESS,
        Some('e' | '6') => WARNING,
        _ => QUIET,
    };
    let mut head = Vec::new();
    let body = match s.strip_prefix('[').and_then(|rest| rest.split_once("] ")) {
        Some((bot, rest))
            if (1..=16).contains(&bot.len())
                && bot.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            head.extend([theme::text(bot, MUTED), theme::text("  ", QUIET)]);
            rest
        }
        _ => s,
    };
    let mut carried = String::new();
    let lines = body
        .split('\n')
        .enumerate()
        .map(|(i, line)| {
            let mut parts = if i == 0 { std::mem::take(&mut head) } else { Vec::new() };
            parts.extend(theme::legacy(&format!("{carried}{line}")));
            carried.push_str(&trailing_codes(line));
            parts
        })
        .collect();
    railed(mark, lines)
}

pub fn chat(s: &str) -> BytesMut {
    chat_component(&message(s))
}

pub fn chat_component(component: &nbt::Tag) -> BytesMut {
    let mut b = packet(0x77);
    nbt::write(&mut b, component);
    b.put_u8(0);
    b
}

pub fn error(message: &str) -> BytesMut {
    chat_component(&railed(
        ERROR,
        message.lines().map(|line| vec![theme::text(line, TEXT)]).collect(),
    ))
}

pub fn chat_line(name: &str, input: &str) -> BytesMut {
    chat_component(&join(vec![
        theme::text(name, MUTED),
        theme::text("  ", QUIET),
        theme::text(input, TEXT),
    ]))
}

pub fn disconnect_notice(
    server: &str,
    peer: Option<std::net::SocketAddr>,
    kicked: bool,
    reason: &str,
) -> BytesMut {
    let field = |key: &str, value: &str| {
        vec![theme::text(&format!("{key}  "), MUTED), theme::text(value, TEXT)]
    };
    let mut target = field("Сервер", server);
    if let Some(addr) = peer {
        if server.parse::<std::net::SocketAddr>() != Ok(addr)
            && server != format!("{}:{}", addr.ip(), addr.port())
        {
            target.push(theme::text(&format!("  {addr}"), QUIET));
        }
    }
    let mut lines = vec![
        vec![theme::strong(
            if kicked { "Кик с сервера" } else { "Соединение прервано" },
            WARNING,
        )],
        target,
    ];
    let mut reason = reason.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.push(field("Причина", reason.next().unwrap_or("не указана")));
    lines.extend(reason.map(|line| vec![theme::text(line, TEXT)]));
    lines.push(vec![theme::text("Ты в лобби", MUTED)]);
    chat_component(&railed(WARNING, lines))
}

pub fn motd() -> serde_json::Value {
    use serde_json::json;
    let mut extra = brand_json();
    extra.extend([
        json!({"text": "   1.21.11", "color": QUIET}),
        json!({"text": "\nЛобби и боты   ", "color": MUTED}),
        json!({"text": DISCORD, "color": QUIET}),
    ]);
    json!({"text": "", "extra": extra})
}

fn brand_json() -> Vec<serde_json::Value> {
    use serde_json::json;
    theme::BRAND
        .iter()
        .map(|(part, color)| json!({"text": part, "color": color, "bold": true}))
        .collect()
}

pub fn kick_json(message: &str) -> String {
    use serde_json::json;
    let mut extra = brand_json();
    extra.extend([
        json!({"text": format!("\n\n{message}"), "color": TEXT}),
        json!({"text": format!("\n\n{DISCORD}"), "color": QUIET}),
    ]);
    json!({"text": "", "extra": extra}).to_string()
}

pub fn kick(message: &str) -> BytesMut {
    let mut b = packet(0x20);
    nbt::write(
        &mut b,
        &join(vec![
            brand(),
            theme::text(&format!("\n\n{message}"), TEXT),
            theme::text(&format!("\n\n{DISCORD}"), QUIET),
        ]),
    );
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::{scoreboard, welcome};
    use bytes::Buf;
    use std::io::Cursor;

    fn decode_row(packet: &BytesMut) -> (String, i32, nbt::Tag) {
        let mut c = Cursor::new(packet.as_ref());
        assert_eq!(read_varint(&mut c).unwrap(), 0x6c);
        let holder = read_string(&mut c, 64).unwrap();
        assert_eq!(read_string(&mut c, 64).unwrap(), "omarproxy");
        let score = read_varint(&mut c).unwrap();
        assert_eq!(c.get_u8(), 1);
        let display = nbt::read(&mut c).unwrap().unwrap();
        assert_eq!(c.get_u8(), 1);
        assert_eq!(read_varint(&mut c).unwrap(), 0);
        assert_eq!(c.remaining(), 0);
        (holder, score, display)
    }

    fn visible_text(tag: &nbt::Tag) -> String {
        match tag {
            nbt::Tag::String(value) => String::from_utf8_lossy(value).into_owned(),
            nbt::Tag::List(_, values) => values.iter().map(visible_text).collect(),
            nbt::Tag::Compound(fields) => fields
                .iter()
                .filter(|(name, _)| matches!(name.as_slice(), b"text" | b"extra"))
                .map(|(_, value)| visible_text(value))
                .collect(),
            _ => String::new(),
        }
    }

    #[test]
    fn sidebar_is_single_column_and_updates_in_place() {
        let guest = scoreboard("Omar", 3, true, None);
        assert_eq!(guest.len(), 13);
        let guest_rows: Vec<_> = guest[3..].iter().map(decode_row).collect();
        assert_eq!(guest_rows.len(), 8);
        for (i, (holder, score, _)) in guest_rows.iter().enumerate() {
            assert_eq!(holder, &format!("omar_line_{i}"));
            assert_eq!(*score, 8 - i as i32);
        }
        assert_eq!(visible_text(&guest_rows[0].2), "");
        assert_eq!(visible_text(&guest_rows[1].2), "Omar");
        assert_eq!(visible_text(&guest_rows[2].2), "Статус  Гость");
        assert_eq!(visible_text(&guest_rows[3].2), "В лобби  3");
        assert_eq!(visible_text(&guest_rows[5].2), "/login  вход");
        assert_eq!(visible_text(&guest_rows[7].2), "/help  команды");

        let account = scoreboard("Omar", 4, false, Some(("PRO", 5)));
        let account_rows: Vec<_> = account.iter().map(decode_row).collect();
        assert_eq!(account_rows.len(), guest_rows.len());
        for (guest, account) in guest_rows.iter().zip(&account_rows) {
            assert_eq!((&guest.0, guest.1), (&account.0, account.1));
        }
        assert_eq!(visible_text(&account_rows[2].2), "Тариф  PRO");
        assert_eq!(visible_text(&account_rows[3].2), "Лимит ботов  5");
        assert_eq!(visible_text(&account_rows[4].2), "В лобби  4");
        assert_eq!(visible_text(&account_rows[6].2), "/omar  меню");
    }

    #[test]
    fn messages_keep_text_and_make_commands_clickable() {
        let tag = message("§aГотово. §7Статус: /bots list\n§7Активация: dsc.gg/omarbots");
        assert_eq!(
            visible_text(&tag),
            "▎ Готово. Статус: /bots list\n▎ Активация: dsc.gg/omarbots"
        );
        let packet = chat("§b/login §7<пароль> §8(/l)");
        let has = |needle: &str| packet.windows(needle.len()).any(|s| s == needle.as_bytes());
        assert!(has("suggest_command") && has("/login ") && has("open_url") == false);
        assert!(chat("dsc.gg/omarbots")
            .windows(23)
            .any(|s| s == b"https://dsc.gg/omarbots"));
        for plain in ["1.12.1/2", "CONNECT 3/10", "a/b", "/ 1500"] {
            let packet = chat(plain);
            assert!(!packet.windows(11).any(|s| s == b"click_event"), "{plain}");
        }
    }

    #[test]
    fn welcome_and_kick_carry_components() {
        let packets = welcome(theme::text("/login", theme::ACCENT));
        assert_eq!(
            packets.iter().map(|p| p[0]).collect::<Vec<_>>(),
            [0x71, 0x6e, 0x70]
        );
        assert_eq!(packets[0].len(), 13);
        let kick = kick("Время входа истекло.");
        let mut c = Cursor::new(&kick[1..]);
        assert!(visible_text(&nbt::read(&mut c).unwrap().unwrap()).contains("Время входа истекло."));
        assert!(kick_json("x").contains("dsc.gg/omarbots"));
        assert!(motd()["extra"].as_array().unwrap().len() >= 5);
    }
}
