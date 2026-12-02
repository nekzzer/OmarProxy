pub mod scoreboard;
pub mod tab;
pub mod title;

pub use scoreboard::scoreboard;
pub mod actionbar;
pub use actionbar::{actionbar_packet, Tps, UPDATE_TIME};
pub use tab::{tab, tab_header};
pub use title::welcome;

use crate::protocol::nbt;
use crate::ui::theme::{self, join, ACCENT, MUTED};

pub(crate) fn spacer() -> nbt::Tag {
    theme::text("", theme::TEXT)
}

fn shortcut(command: &str, label: &str) -> nbt::Tag {
    join(vec![
        theme::text(command, ACCENT),
        theme::text(&format!("  {label}"), MUTED),
    ])
}

fn field(label: &str, value: &str, color: &str) -> nbt::Tag {
    join(vec![
        theme::text(&format!("{label}  "), MUTED),
        theme::text(value, color),
    ])
}
