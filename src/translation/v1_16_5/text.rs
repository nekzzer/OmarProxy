
use crate::protocol::nbt::Tag;
use serde_json::Value;

pub fn mutf8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.encode_utf16() {
        match c {
            1..=0x7f => out.push(c as u8),
            0 | 0x80..=0x7ff => {
                out.push(0xc0 | (c >> 6) as u8);
                out.push(0x80 | (c & 0x3f) as u8);
            }
            _ => {
                out.push(0xe0 | (c >> 12) as u8);
                out.push(0x80 | ((c >> 6) & 0x3f) as u8);
                out.push(0x80 | (c & 0x3f) as u8);
            }
        }
    }
    out.truncate(u16::MAX as usize);
    out
}

pub fn from_mutf8(b: &[u8]) -> String {
    let mut units = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let x = u16::from(b[i]);
        if x < 0x80 {
            units.push(x);
            i += 1;
        } else if x & 0xe0 == 0xc0 && i + 1 < b.len() {
            units.push((x & 0x1f) << 6 | (u16::from(b[i + 1]) & 0x3f));
            i += 2;
        } else if i + 2 < b.len() {
            units.push((x & 0x0f) << 12 | (u16::from(b[i + 1]) & 0x3f) << 6 | (u16::from(b[i + 2]) & 0x3f));
            i += 3;
        } else {
            i += 1;
        }
    }
    String::from_utf16_lossy(&units)
}

pub fn s(v: &str) -> Tag {
    Tag::String(mutf8(v))
}

fn compound(fields: Vec<(&str, Tag)>) -> Tag {
    Tag::Compound(fields.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect())
}

pub fn plain(text: &str) -> Tag {
    s(text)
}

pub fn json(text: &str) -> Tag {
    match serde_json::from_str::<Value>(text) {
        Ok(v) => component(&v),
        Err(_) => s(text),
    }
}

fn as_compound(v: &Value) -> Tag {
    match component(v) {
        Tag::String(t) => Tag::Compound(vec![(b"text".to_vec(), Tag::String(t))]),
        t => t,
    }
}

fn list(values: &[Value]) -> Tag {
    Tag::List(10, values.iter().map(as_compound).collect())
}

pub fn component(v: &Value) -> Tag {
    match v {
        Value::Null => s(""),
        Value::Bool(b) => s(if *b { "true" } else { "false" }),
        Value::Number(n) => s(&n.to_string()),
        Value::String(t) => s(t),
        Value::Array(a) => {
            if a.is_empty() {
                s("")
            } else {
                compound(vec![("text", s("")), ("extra", list(a))])
            }
        }
        Value::Object(o) => {
            let mut out = Vec::new();
            for (k, v) in o {
                let tag = match k.as_str() {
                    "extra" | "with" => match v {
                        Value::Array(a) if !a.is_empty() => list(a),
                        _ => continue,
                    },
                    "separator" => as_compound(v),
                    "clickEvent" => match click(v) {
                        Some(t) => {
                            out.push((b"click_event".to_vec(), t));
                            continue;
                        }
                        None => continue,
                    },
                    "hoverEvent" => match hover(v) {
                        Some(t) => {
                            out.push((b"hover_event".to_vec(), t));
                            continue;
                        }
                        None => continue,
                    },
                    "bold" | "italic" | "underlined" | "strikethrough" | "obfuscated"
                    | "interpret" => match v {
                        Value::Bool(b) => Tag::Byte(i8::from(*b)),
                        Value::String(t) => Tag::Byte(i8::from(t == "true")),
                        _ => continue,
                    },
                    "score" => match v {
                        Value::Object(score) => compound(
                            score
                                .iter()
                                .filter_map(|(k, v)| v.as_str().map(|t| (k.as_str(), s(t))))
                                .collect(),
                        ),
                        _ => continue,
                    },
                    "text" | "translate" | "color" | "insertion" | "font" | "selector"
                    | "keybind" | "nbt" | "block" | "entity" | "storage" => match v {
                        Value::String(t) => s(t),
                        Value::Number(n) => s(&n.to_string()),
                        Value::Bool(b) => s(if *b { "true" } else { "false" }),
                        _ => continue,
                    },
                    _ => continue,
                };
                out.push((k.as_bytes().to_vec(), tag));
            }
            if out.is_empty() {
                return s("");
            }
            if !out.iter().any(|(k, _)| {
                matches!(
                    k.as_slice(),
                    b"text" | b"translate" | b"score" | b"selector" | b"keybind" | b"nbt"
                )
            }) {
                out.insert(0, (b"text".to_vec(), s("")));
            }
            Tag::Compound(out)
        }
    }
}

fn click(v: &Value) -> Option<Tag> {
    let action = v.get("action")?.as_str()?;
    let value = match v.get("value")? {
        Value::String(t) => t.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let (key, tag) = match action {
        "open_url" => ("url", s(&value)),
        "run_command" | "suggest_command" => ("command", s(&value)),
        "change_page" => ("page", Tag::Int(value.trim().parse().ok()?)),
        "copy_to_clipboard" => ("value", s(&value)),
        _ => return None,
    };
    Some(compound(vec![("action", s(action)), (key, tag)]))
}

fn hover(v: &Value) -> Option<Tag> {
    if v.get("action")?.as_str()? != "show_text" {
        return None;
    }
    let value = v.get("contents").or_else(|| v.get("value"))?;
    Some(compound(vec![("action", s("show_text")), ("value", component(value))]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts_components() {
        assert_eq!(json("\"hi\""), s("hi"));
        assert_eq!(json("not json"), s("not json"));
        let t = json(r#"{"text":"a","bold":true,"extra":["b",{"text":"c","color":"red"}],"clickEvent":{"action":"run_command","value":"/x"}}"#);
        let Tag::Compound(f) = t else { panic!() };
        assert!(f.iter().any(|(k, v)| k == b"bold" && *v == Tag::Byte(1)));
        assert!(f.iter().any(|(k, v)| k == b"extra" && matches!(v, Tag::List(10, l) if l.len() == 2)));
        assert!(f.iter().any(|(k, _)| k == b"click_event"));
    }
    #[test]
    fn mutf8_roundtrip() {
        for t in ["Привет", "a\0b", "😀"] {
            assert_eq!(from_mutf8(&mutf8(t)), t);
        }
    }
}
