use crate::protocol::nbt::Tag;

pub const TEXT: &str = "#ecebe6";
pub const MUTED: &str = "#a9a8a1";
pub const QUIET: &str = "#76756f";
pub const ACCENT: &str = "#9fb3ff";
pub const SUCCESS: &str = "#8fd19e";
pub const WARNING: &str = "#ecc77a";
pub const ERROR: &str = "#f08080";
pub const GOLD: &str = "#e3bf7c";
pub const DISCORD: &str = "dsc.gg/omarbots";
pub const WIDTH: i32 = 308;
pub const HALF: i32 = 150;

pub fn s(value: &str) -> Tag {
    if value.bytes().all(|b| b != 0 && b < 0xf0) {
        return Tag::String(value.as_bytes().to_vec());
    }
    let mut encoded = bytes::BytesMut::new();
    crate::protocol::text(&mut encoded, value);
    Tag::String(encoded[3..].to_vec())
}

pub fn compound(fields: Vec<(&str, Tag)>) -> Tag {
    Tag::Compound(
        fields
            .into_iter()
            .map(|(key, value)| (key.as_bytes().to_vec(), value))
            .collect(),
    )
}

pub fn text(value: &str, color: &str) -> Tag {
    compound(vec![
        ("text", s(value)),
        ("color", s(color)),
        ("italic", Tag::Byte(0)),
    ])
}

pub fn strong(value: &str, color: &str) -> Tag {
    compound(vec![
        ("text", s(value)),
        ("color", s(color)),
        ("bold", Tag::Byte(1)),
    ])
}

pub fn join(parts: Vec<Tag>) -> Tag {
    compound(vec![("text", s("")), ("extra", Tag::List(10, parts))])
}

pub const BRAND: [(&str, &str); 2] = [("Omar", TEXT), ("Proxy", ACCENT)];

pub fn brand() -> Tag {
    join(BRAND.iter().map(|(part, color)| strong(part, color)).collect())
}

pub fn plan_color(plan: &str) -> &'static str {
    match plan.to_ascii_uppercase().as_str() {
        "STARTER" => SUCCESS,
        "PRO" => ACCENT,
        "ULTRA" => GOLD,
        _ => MUTED,
    }
}

fn hover(label: &str) -> (&'static str, Tag) {
    (
        "hover_event",
        compound(vec![
            ("action", s("show_text")),
            ("value", text(label, MUTED)),
        ]),
    )
}

pub fn suggest(parts: Vec<Tag>, command: &str) -> Tag {
    compound(vec![
        ("text", s("")),
        (
            "click_event",
            compound(vec![
                ("action", s("suggest_command")),
                ("command", s(command)),
            ]),
        ),
        hover("Вставить в чат"),
        ("extra", Tag::List(10, parts)),
    ])
}

pub fn link(label: &str, color: &str) -> Tag {
    compound(vec![
        ("text", s(label)),
        ("color", s(color)),
        (
            "click_event",
            compound(vec![
                ("action", s("open_url")),
                ("url", s(&format!("https://{label}"))),
            ]),
        ),
        hover("Открыть ссылку"),
    ])
}

#[derive(Clone, Copy, PartialEq)]
struct Style {
    color: &'static str,
    bold: bool,
    italic: bool,
    underlined: bool,
    strikethrough: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Link {
    None,
    Command(usize, bool),
    Discord,
}

fn command_end(chars: &[char], start: usize) -> Option<usize> {
    if start > 0 && !(chars[start - 1].is_whitespace() || chars[start - 1] == '(') {
        return None;
    }
    let mut end = start + 1;
    while chars.get(end).is_some_and(char::is_ascii_lowercase) {
        end += 1;
    }
    if end == start + 1 || chars.get(end).is_some_and(|c| c.is_alphanumeric() || *c == '/') {
        return None;
    }
    while chars.get(end) == Some(&' ') {
        let mut word = end + 1;
        while chars
            .get(word)
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '.')
        {
            word += 1;
        }
        while word > end + 1 && chars[word - 1] == '.' {
            word -= 1;
        }
        if word == end + 1 || chars.get(word).is_some_and(|c| c.is_alphanumeric()) {
            break;
        }
        end = word;
    }
    Some(end)
}

pub fn legacy(input: &str) -> Vec<Tag> {
    let plain = Style {
        color: TEXT,
        bold: false,
        italic: false,
        underlined: false,
        strikethrough: false,
    };
    let mut style = plain;
    let mut chars = Vec::new();
    let mut styles = Vec::new();
    let mut source = input.chars();
    while let Some(c) = source.next() {
        if c != '§' {
            chars.push(c);
            styles.push(style);
            continue;
        }
        let color = |color| Style { color, ..plain };
        style = match source.next().map(|code| code.to_ascii_lowercase()) {
            Some('0' | '8') => color(QUIET),
            Some('7') => color(MUTED),
            Some('a' | '2') => color(SUCCESS),
            Some('b' | '3') => color(ACCENT),
            Some('c' | '4') => color(ERROR),
            Some('e') => color(GOLD),
            Some('6') => color(WARNING),
            Some('9' | '1') => color(ACCENT),
            Some('d' | '5') => color("#c9b3f0"),
            Some('l') => Style { bold: true, ..style },
            Some('o') => Style { italic: true, ..style },
            Some('n') => Style { underlined: true, ..style },
            Some('m') => Style { strikethrough: true, ..style },
            Some('k') => style,
            _ => plain,
        };
    }

    let discord: Vec<char> = DISCORD.chars().collect();
    let mut links = vec![Link::None; chars.len()];
    let mut i = 0;
    while i < chars.len() {
        let end = if chars[i..].starts_with(&discord) {
            links[i..i + discord.len()].fill(Link::Discord);
            i + discord.len()
        } else if let Some(end) = (chars[i] == '/').then(|| command_end(&chars, i)).flatten() {
            let arguments = chars.get(end) == Some(&' ')
                && matches!(chars.get(end + 1), Some('<' | '['));
            links[i..end].fill(Link::Command(i, arguments));
            end
        } else {
            i + 1
        };
        i = end;
    }

    let mut parts = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = start + 1;
        while end < chars.len() && styles[end] == styles[start] && links[end] == links[start] {
            end += 1;
        }
        let value: String = chars[start..end].iter().collect();
        let style = styles[start];
        let piece = |color: &str| {
            let mut fields = vec![
                ("text", s(&value)),
                ("color", s(color)),
                ("italic", Tag::Byte(style.italic.into())),
            ];
            for (name, enabled) in [
                ("bold", style.bold),
                ("underlined", style.underlined),
                ("strikethrough", style.strikethrough),
            ] {
                if enabled {
                    fields.push((name, Tag::Byte(1)));
                }
            }
            compound(fields)
        };
        parts.push(match links[start] {
            Link::None => piece(style.color),
            Link::Discord => link(DISCORD, ACCENT),
            Link::Command(from, arguments) => {
                let mut command = String::new();
                let mut run = from;
                while run < chars.len() && links[run] == links[start] {
                    command.push(chars[run]);
                    run += 1;
                }
                if arguments {
                    command.push(' ');
                }
                suggest(vec![piece(ACCENT)], &command)
            }
        });
        start = end;
    }
    parts
}

pub fn title(name: &str) -> Tag {
    strong(name, TEXT)
}

pub fn gap() -> Tag {
    line(text(" ", TEXT))
}

pub fn row(key: &str, value: &str, color: &str) -> Tag {
    line(join(vec![
        text(&format!("{key}   "), MUTED),
        text(value, color),
    ]))
}

pub fn label(value: &str) -> Tag {
    text(value, TEXT)
}

pub fn primary(value: &str) -> Tag {
    strong(value, ACCENT)
}

pub fn danger(value: &str) -> Tag {
    text(value, ERROR)
}

pub fn tip(label: Tag, command: &str, width: i32, tooltip: &str) -> Tag {
    let mut tag = button(label, command, width);
    if let Tag::Compound(fields) = &mut tag {
        fields.push((b"tooltip".to_vec(), text(tooltip, MUTED)));
    }
    tag
}

pub fn line(contents: Tag) -> Tag {
    compound(vec![
        ("type", s("minecraft:plain_message")),
        ("contents", contents),
        ("width", Tag::Int(WIDTH)),
    ])
}

pub fn input(key: &str, label: &str, initial: &str, max_length: i32) -> Tag {
    compound(vec![
        ("key", s(key)),
        ("type", s("minecraft:text")),
        ("label", text(label, TEXT)),
        ("initial", s(initial)),
        ("width", Tag::Int(WIDTH)),
        ("max_length", Tag::Int(max_length)),
    ])
}

pub fn button(label: Tag, command: &str, width: i32) -> Tag {
    let action = if command.contains("$(") {
        compound(vec![
            ("type", s("minecraft:dynamic/run_command")),
            ("template", s(command)),
        ])
    } else {
        compound(vec![
            ("type", s("minecraft:run_command")),
            ("command", s(command)),
        ])
    };
    compound(vec![
        ("label", label),
        ("width", Tag::Int(width)),
        ("action", action),
    ])
}

pub fn back() -> Tag {
    button(text("Назад в меню", MUTED), "omar", HALF)
}
