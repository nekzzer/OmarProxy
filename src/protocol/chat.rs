use super::{nbt, read_varint};
use std::io::Cursor;

pub fn plain_text(input: &str) -> String {
    let mut out = String::new();
    let mut s = input;
    let mut count = 0;
    while !s.is_empty() && count < 512 {
        let c = s.chars().next().unwrap();
        s = &s[c.len_utf8()..];
        if c == '\x1b' {
            if let Some(args) = s.strip_prefix('[') {
                let args =
                    args.trim_start_matches(|c: char| c.is_ascii_digit() || c == ';' || c == ':');
                if let Some(rest) = args.strip_prefix('m') {
                    s = rest;
                }
            }
            continue;
        }
        if c == '§' || c == '&' {
            if let Some(rgb) = s.strip_prefix('#').and_then(|s| s.get(..6)) {
                if rgb.bytes().all(|b| b.is_ascii_hexdigit()) {
                    s = &s[7..];
                    continue;
                }
            }
            if let Some(&code) = s.as_bytes().first() {
                if b"0123456789abcdefklmnorx".contains(&code.to_ascii_lowercase())
                    && (c == '§'
                        || !out.ends_with(|p: char| p.is_ascii_alphanumeric())
                        || code.is_ascii_lowercase())
                    && !(c == '&' && s.as_bytes().get(1) == Some(&b'='))
                {
                    s = &s[1..];
                    continue;
                }
            }
        }
        if !c.is_control() || c == '\n' {
            out.push(c);
            count += 1;
        }
    }
    out
}

pub fn login_reason(json: &str) -> String {
    let json = json.trim();
    if json.starts_with(['{', '[', '"']) {
        plain_text(&ghast::protocol::chat::to_plain_text(json))
    } else {
        plain_text(json)
    }
}

pub fn plain(tag: &nbt::Tag) -> String {
    fn visible(tag: &nbt::Tag, out: &mut String) {
        if out.len() >= 8192 {
            return;
        }
        match tag {
            nbt::Tag::String(s) => out.push_str(
                &ghast::protocol::nbt::decode_mutf8(s)
                    .unwrap_or_else(|_| String::from_utf8_lossy(s).into_owned()),
            ),
            nbt::Tag::List(_, parts) => parts.iter().for_each(|p| visible(p, out)),
            nbt::Tag::Compound(fields) => {
                let get = |key: &[u8]| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
                if let Some(t) = get(b"text")
                    .or_else(|| get(b""))
                    .or_else(|| get(b"fallback"))
                    .or_else(|| get(b"translate"))
                {
                    visible(t, out);
                }
                if let Some(nbt::Tag::List(_, args)) = get(b"with") {
                    for arg in args {
                        out.push(' ');
                        visible(arg, out);
                    }
                }
                if let Some(extra) = get(b"extra") {
                    visible(extra, out);
                }
            }
            _ => {}
        }
    }
    let mut out = String::new();
    visible(tag, &mut out);
    out
}

pub fn component_text(c: &mut Cursor<&[u8]>) -> String {
    match nbt::read(c) {
        Ok(Some(tag)) => plain(&tag),
        _ => String::new(),
    }
}

pub fn disconnect_reason(frame: &[u8]) -> String {
    let mut c = Cursor::new(frame);
    let reason = read_varint(&mut c)
        .ok()
        .map(|_| login_reason(&component_text(&mut c)))
        .unwrap_or_default();
    if reason.trim().is_empty() {
        "Сервер закрыл соединение".into()
    } else {
        reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kick_metadata_and_emoticons() {
        use crate::protocol::{packet, text};
        let mut frame = packet(2);
        text(
            &mut frame,
            r#"{"text":"black :)","color":"black","extra":[{"text":" 😀","color":"yellow"}]}"#,
        );
        assert_eq!(disconnect_reason(&frame), "black :) 😀");
        let mut emoji = packet(0x77);
        text(&mut emoji, "ಠ_ಠ :) 😀");
        assert!(emoji
            .windows(6)
            .any(|s| s == [0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]));
        assert_eq!(component_text(&mut Cursor::new(&emoji[1..])), "ಠ_ಠ :) 😀");
    }
    #[test]
    fn removes_formatting_but_keeps_message_content() {
        assert_eq!(
            plain_text("§x§1§2§3§4§5§6§lТест§r &aOK &#ff00aaRGB & R&D"),
            "Тест OK RGB & R&D"
        );
        assert_eq!(plain_text("\x1b[31mошибка\x1b[0m"), "ошибка");
        assert_eq!(
            login_reason(r#"{"text":"§cНет","color":"red","extra":[{"text":" входа"}]}"#),
            "Нет входа"
        );
    }
}
