
use crate::protocol::nbt::Tag;
use crate::ui::theme::{self, compound, s, MUTED, QUIET};
use bytes::BytesMut;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const HOLD: Duration = Duration::from_millis(2000);
const MEMORY: Duration = Duration::from_secs(10);
const PER_TICK: usize = 6;
const PENDING: usize = 64;

pub enum Text {
    Component(Tag),
    Legacy(String),
}

impl Text {
    fn component(self) -> Tag {
        match self {
            Text::Component(t) => t,
            Text::Legacy(s) => theme::join(theme::legacy(&s)),
        }
    }
}

struct Entry {
    key: String,
    component: Tag,
    bots: Vec<String>,
    first: Instant,
}

#[derive(Default)]
struct Feed {
    pending: Vec<Entry>,
    recent: VecDeque<(String, Instant)>,
    dropped: usize,
}

impl Feed {
    fn remember(&mut self, key: String) {
        let now = Instant::now();
        self.recent.retain(|(_, at)| now.duration_since(*at) < MEMORY);
        if self.recent.len() >= 512 {
            self.recent.pop_front();
        }
        self.recent.push_back((key, now));
    }
    fn knows(&self, key: &str) -> bool {
        self.recent
            .iter()
            .any(|(k, at)| k == key && at.elapsed() < MEMORY)
    }
}

fn feeds() -> std::sync::MutexGuard<'static, HashMap<String, Feed>> {
    static F: OnceLock<Mutex<HashMap<String, Feed>>> = OnceLock::new();
    F.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn key(plain: &str, names: &[String]) -> String {
    let mut out = String::with_capacity(plain.len());
    let mut chars = plain.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if !c.is_control() {
            out.push(c);
        }
    }
    let mut names: Vec<&String> = names.iter().filter(|n| !n.is_empty()).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        if out.contains(n.as_str()) {
            out = out.replace(n.as_str(), "\u{1}");
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain_of(text: &Text) -> String {
    match text {
        Text::Component(t) => crate::protocol::plain(t),
        Text::Legacy(s) => s.clone(),
    }
}

pub fn received(owner: &str, bot: &str, text: Text, names: &[String]) {
    let plain = plain_of(&text);
    if plain.trim().is_empty() {
        return;
    }
    let key = key(&plain, names);
    if own_presence(&key, owner) {
        return;
    }
    let mut feeds = feeds();
    let feed = feeds.entry(owner.to_owned()).or_default();
    if feed.knows(&key) {
        return;
    }
    if let Some(e) = feed.pending.iter_mut().find(|e| e.key == key) {
        if !e.bots.iter().any(|b| b == bot) {
            e.bots.push(bot.to_owned());
        }
        return;
    }
    if feed.pending.len() >= PENDING {
        feed.pending.remove(0);
        feed.dropped += 1;
    }
    feed.pending.push(Entry {
        key,
        component: text.component(),
        bots: vec![bot.to_owned()],
        first: Instant::now(),
    });
}

fn own_presence(key: &str, owner: &str) -> bool {
    let presence = ["multiplayer.player.joined", "multiplayer.player.left"]
        .iter()
        .any(|k| key.starts_with(k));
    presence && (key.contains('\u{1}') || key.to_lowercase().contains(&owner.to_lowercase()))
}

pub fn player_saw(owner: &str, plain: &str, names: &[String]) {
    if plain.trim().is_empty() {
        return;
    }
    let key = key(plain, names);
    let mut feeds = feeds();
    let feed = feeds.entry(owner.to_owned()).or_default();
    feed.pending.retain(|e| e.key != key);
    feed.remember(key);
}

pub fn forget(owner: &str) {
    feeds().remove(owner);
}

pub fn count(n: usize) -> String {
    format!("{n} {}", bots_word(n))
}

fn bots_word(n: usize) -> &'static str {
    match (n % 10, n % 100) {
        (1, r) if r != 11 => "бот",
        (2..=4, r) if !(12..=14).contains(&r) => "бота",
        _ => "ботов",
    }
}

fn line(entry: Entry) -> Tag {
    let n = entry.bots.len();
    let label = if n == 1 { entry.bots[0].clone() } else { count(n) };
    let mut names: Vec<&str> = entry.bots.iter().map(String::as_str).take(16).collect();
    let more = n.saturating_sub(names.len());
    let mut list = names.join(", ");
    names.clear();
    if more > 0 {
        list.push_str(&format!(" и ещё {more}"));
    }
    let tag = compound(vec![
        ("text", s(&label)),
        ("color", s(MUTED)),
        (
            "hover_event",
            compound(vec![
                ("action", s("show_text")),
                (
                    "value",
                    theme::join(vec![
                        theme::text("Получили: ", QUIET),
                        theme::text(&list, MUTED),
                        theme::text("\nНажми, чтобы ответить", QUIET),
                    ]),
                ),
            ]),
        ),
        (
            "click_event",
            compound(vec![
                ("action", s("suggest_command")),
                ("command", s("/bots chat ")),
            ]),
        ),
    ]);
    theme::join(vec![
        theme::text("▎ ", QUIET),
        tag,
        theme::text("  ", QUIET),
        entry.component,
    ])
}

pub fn take(owner: &str) -> Vec<BytesMut> {
    let mut feeds = feeds();
    let Some(feed) = feeds.get_mut(owner) else {
        return Vec::new();
    };
    let now = Instant::now();
    let mut ready = Vec::new();
    let mut i = 0;
    while i < feed.pending.len() && ready.len() < PER_TICK {
        if now.duration_since(feed.pending[i].first) >= HOLD {
            ready.push(feed.pending.remove(i));
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    if feed.dropped > 0 {
        let n = std::mem::take(&mut feed.dropped);
        out.push(crate::ui::packet_handler::chat(&format!(
            "§7Пропущено сообщений ботов: {n}"
        )));
    }
    for entry in ready {
        feed.remember(entry.key.clone());
        out.push(crate::ui::packet_handler::chat_component(&line(entry)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merges_copies_and_skips_seen() {
        let names = vec!["Bot_1".to_owned(), "Bot_12".to_owned()];
        let owner = "feed_test";
        received(owner, "Bot_1", Text::Legacy("§aWelcome Bot_1!".into()), &names);
        received(owner, "Bot_12", Text::Legacy("§aWelcome Bot_12!".into()), &names);
        received(owner, "Bot_1", Text::Legacy("seen line".into()), &names);
        received(owner, "Bot_1", Text::Legacy("multiplayer.player.joined Bot_12".into()), &names);
        received(owner, "Bot_1", Text::Legacy("multiplayer.player.joined feed_test".into()), &names);
        player_saw(owner, "seen line", &names);
        {
            let mut f = feeds();
            let feed = f.get_mut(owner).unwrap();
            assert_eq!(feed.pending.len(), 1);
            assert_eq!(feed.pending[0].bots.len(), 2);
            feed.pending[0].first -= HOLD;
        }
        assert_eq!(take(owner).len(), 1);
        received(owner, "Bot_1", Text::Legacy("Welcome Bot_1!".into()), &names);
        assert!(feeds()[owner].pending.is_empty());
        forget(owner);
    }
    #[test]
    fn plural() {
        assert_eq!(bots_word(1), "бот");
        assert_eq!(bots_word(3), "бота");
        assert_eq!(bots_word(12), "ботов");
        assert_eq!(bots_word(21), "бот");
    }
}
