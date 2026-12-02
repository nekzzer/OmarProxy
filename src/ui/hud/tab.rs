use super::shortcut;
use crate::bots::Quota;
use crate::protocol::*;
use crate::ui::theme::{self, brand, join, ERROR, GOLD, MUTED, QUIET, TEXT, WARNING};
use bytes::BytesMut;

fn bot_load(Quota { online, limit }: Quota) -> nbt::Tag {
    const CELLS: usize = 10;
    let (filled, color) = if online == 0 || limit == 0 {
        (0, MUTED)
    } else if online >= limit {
        (CELLS, ERROR)
    } else {
        let filled = (online as u128 * CELLS as u128 / limit as u128) as usize;
        let color = if online >= limit - limit / 5 {
            WARNING
        } else if online >= limit / 2 {
            GOLD
        } else {
            TEXT
        };
        (filled.max(1), color)
    };
    join(vec![
        theme::text("Боты  ", MUTED),
        theme::text(&online.to_string(), color),
        theme::text(&format!(" / {limit}   "), QUIET),
        theme::text(&"|".repeat(filled * 2), color),
        theme::text(&"|".repeat((CELLS - filled) * 2), QUIET),
    ])
}

pub fn tab_header(server: Option<&str>, bots: Option<Quota>) -> nbt::Tag {
    let newline = || theme::text("\n", TEXT);
    let mut lines = vec![
        newline(),
        brand(),
        newline(),
        theme::text(server.unwrap_or("Лобби"), MUTED),
    ];
    if let Some(bots) = bots {
        lines.extend([newline(), bot_load(bots)]);
    }
    lines.push(newline());
    join(lines)
}

pub fn tab(server: Option<&str>, bots: Option<Quota>) -> BytesMut {
    let mut footer = vec![theme::text("\n", TEXT)];
    if bots.is_some() {
        footer.extend([shortcut("/omar", "меню"), theme::text("      ", QUIET)]);
    }
    footer.extend([
        shortcut("/help", "команды"),
        theme::text("\n", QUIET),
    ]);
    let mut b = packet(0x78);
    nbt::write(&mut b, &tab_header(server, bots));
    nbt::write(&mut b, &join(footer));
    b
}
