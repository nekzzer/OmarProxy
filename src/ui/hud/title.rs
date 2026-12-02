use crate::protocol::*;
use crate::ui::theme;
use bytes::{BufMut, BytesMut};

const TIMES: i32 = 0x71;
const SUBTITLE: i32 = 0x6e;
const TITLE: i32 = 0x70;
const CLEAR: i32 = 0x0e;

pub fn lag(seconds: u64) -> Vec<BytesMut> {
    let mut times = packet(TIMES);
    for ticks in [0, 40, 10] {
        times.put_i32(ticks);
    }
    let mut sub = packet(SUBTITLE);
    nbt::write(
        &mut sub,
        &theme::join(vec![
            theme::text("нет ответа ", theme::MUTED),
            theme::text(&format!("{seconds} с"), theme::TEXT),
        ]),
    );
    let mut title = packet(TITLE);
    nbt::write(&mut title, &theme::strong("Сервер не отвечает", theme::WARNING));
    vec![times, sub, title]
}

pub fn clear() -> BytesMut {
    let mut b = packet(CLEAR);
    b.put_u8(1);
    b
}

pub fn welcome(subtitle: nbt::Tag) -> Vec<BytesMut> {
    let mut times = packet(TIMES);
    for ticks in [10, 70, 20] {
        times.put_i32(ticks);
    }
    let mut sub = packet(SUBTITLE);
    nbt::write(&mut sub, &subtitle);
    let mut title = packet(TITLE);
    nbt::write(&mut title, &theme::brand());
    vec![times, sub, title]
}
