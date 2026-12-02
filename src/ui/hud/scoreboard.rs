use super::{field, shortcut, spacer};
use crate::protocol::*;
use crate::ui::theme::{self, brand, TEXT, WARNING};
use bytes::{BufMut, BytesMut};

pub fn scoreboard(
    name: &str,
    online: usize,
    initialize: bool,
    account: Option<(&str, usize)>,
) -> Vec<BytesMut> {
    const BLANK_SCORE_FORMAT: i32 = 0;
    let mut out = if initialize {
        let mut remove = packet(0x68);
        write_string(&mut remove, "omarproxy");
        remove.put_u8(1);
        let mut obj = packet(0x68);
        write_string(&mut obj, "omarproxy");
        obj.put_u8(0);
        nbt::write(&mut obj, &brand());
        write_varint(&mut obj, 0);
        obj.put_u8(1);
        write_varint(&mut obj, BLANK_SCORE_FORMAT);
        let mut display = packet(0x60);
        write_varint(&mut display, 1);
        write_string(&mut display, "omarproxy");
        vec![remove, obj, display]
    } else {
        Vec::new()
    };

    let blank = spacer;
    let lobby = field("В лобби", &online.to_string(), TEXT);
    let mut lines = vec![blank(), theme::strong(name, TEXT)];
    if let Some((plan, limit)) = account {
        lines.extend([
            field("Тариф", plan, theme::plan_color(plan)),
            field("Лимит ботов", &limit.to_string(), TEXT),
            lobby,
            blank(),
            shortcut("/omar", "меню"),
        ]);
    } else {
        lines.extend([
            field("Статус", "Гость", WARNING),
            lobby,
            blank(),
            shortcut("/login", "вход"),
            shortcut("/reg", "регистрация"),
        ]);
    }
    lines.push(shortcut("/help", "команды"));

    let line_count = lines.len();
    for (i, line) in lines.into_iter().enumerate() {
        let mut b = packet(0x6c);
        write_string(&mut b, &format!("omar_line_{i}"));
        write_string(&mut b, "omarproxy");
        write_varint(&mut b, (line_count - i) as i32);
        b.put_u8(1);
        nbt::write(&mut b, &line);
        b.put_u8(1);
        write_varint(&mut b, BLANK_SCORE_FORMAT);
        out.push(b);
    }
    out
}
