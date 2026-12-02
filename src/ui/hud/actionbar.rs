use crate::bots::Quota;
use crate::protocol::{nbt, packet};
use crate::ui::theme;
use bytes::BytesMut;
use std::time::{Duration, Instant};

const SET_ACTION_BAR_TEXT: i32 = 0x55;
pub const UPDATE_TIME: i32 = 0x6f;
const MAX_TPS: f64 = 20.0;

#[derive(Default)]
pub struct Tps {
    last: Option<(i64, Instant)>,
    value: Option<f64>,
}

impl Tps {
    pub fn observe(&mut self, world_age: i64, now: Instant) {
        let Some((age, at)) = self.last else {
            self.last = Some((world_age, now));
            return;
        };
        let elapsed = now.duration_since(at);
        if elapsed < Duration::from_millis(500) {
            return;
        }
        let ticks = world_age - age;
        if ticks > 0 {
            self.value = Some((ticks as f64 / elapsed.as_secs_f64()).min(MAX_TPS));
        }
        self.last = Some((world_age, now));
    }

    pub fn value(&self) -> Option<f64> {
        self.value
    }
}

pub fn actionbar_packet(bots: Quota, grounded: usize, tps: Option<f64>, ping_ms: u128) -> BytesMut {
    use theme::{ERROR, MUTED, QUIET, SUCCESS, TEXT, WARNING};
    let bots_color = if bots.limit > 0 && bots.online >= bots.limit { WARNING } else { TEXT };
    let (tps_text, tps_color) = match tps {
        Some(value) if value >= 18.0 => (format!("{value:.1}"), SUCCESS),
        Some(value) if value >= 12.0 => (format!("{value:.1}"), WARNING),
        Some(value) => (format!("{value:.1}"), ERROR),
        None => ("..".to_owned(), QUIET),
    };
    let ping_color = match ping_ms {
        0..=150 => TEXT,
        151..=400 => WARNING,
        _ => ERROR,
    };
    let field = |label: &str, value: String, color: &str| {
        [theme::text(&format!("{label} "), MUTED), theme::text(&value, color)]
    };
    let gap = || theme::text("     ", QUIET);
    let mut parts = Vec::new();
    parts.extend(field("боты", format!("{}/{}", bots.online, bots.limit), bots_color));
    parts.push(gap());
    parts.extend(field("на земле", grounded.to_string(), TEXT));
    parts.push(gap());
    parts.extend(field("tps", tps_text, tps_color));
    parts.push(gap());
    parts.extend(field("пинг", format!("{ping_ms} мс"), ping_color));
    let mut b = packet(SET_ACTION_BAR_TEXT);
    nbt::write(&mut b, &theme::join(parts));
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Buf;
    use std::io::Cursor;

    #[test]
    fn tps_is_ticks_per_second_capped_at_twenty() {
        let start = Instant::now();
        let mut tps = Tps::default();
        tps.observe(100, start);
        assert_eq!(tps.value(), None);
        tps.observe(120, start + Duration::from_secs(1));
        assert_eq!(tps.value(), Some(20.0));
        tps.observe(130, start + Duration::from_secs(2));
        assert_eq!(tps.value(), Some(10.0));
        tps.observe(500, start + Duration::from_secs(3));
        assert_eq!(tps.value(), Some(20.0));
    }

    #[test]
    fn actionbar_is_one_text_component() {
        let p = actionbar_packet(Quota { online: 4, limit: 5 }, 2, Some(19.87), 35);
        let mut c = Cursor::new(p.as_ref());
        assert_eq!(crate::protocol::read_varint(&mut c).unwrap(), SET_ACTION_BAR_TEXT);
        assert!(nbt::read(&mut c).unwrap().is_some());
        assert_eq!(c.remaining(), 0);
        let unknown = actionbar_packet(Quota::default(), 0, None, 0);
        assert!(unknown.len() > 1);
    }
}
