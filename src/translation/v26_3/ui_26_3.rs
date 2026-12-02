use crate::{
    nbt::{self, Tag},
    protocol::*,
};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
fn validate(tag: &Tag, depth: usize) -> Result<()> {
    ensure!(depth < 32, "Text nesting limit");
    match tag {
        Tag::String(_) => Ok(()),
        Tag::List(_, values) => {
            for t in values {
                validate(t, depth + 1)?;
            }
            Ok(())
        }
        Tag::Compound(fields) => {
            ensure!(
                fields
                    .iter()
                    .any(|(k, _)| matches!(k.as_slice(), b"text" | b"translate")),
                "Unsupported component content type"
            );
            for (key, value) in fields {
                match key.as_slice() {
                    b"text" | b"translate" | b"fallback" | b"color" | b"font" | b"insertion" => {
                        ensure!(matches!(value, Tag::String(_)), "Invalid text field")
                    }
                    b"bold" | b"italic" | b"underlined" | b"strikethrough" | b"obfuscated" => {
                        ensure!(matches!(value, Tag::Byte(0 | 1)), "Invalid style boolean")
                    }
                    b"extra" | b"with" => validate(value, depth + 1)?,
                    _ => anyhow::bail!(
                        "Text field requires conversion: {}",
                        String::from_utf8_lossy(key)
                    ),
                }
            }
            Ok(())
        }
        _ => anyhow::bail!("Unsupported component NBT type"),
    }
}
fn component(c: &mut Cursor<&[u8]>, out: &mut BytesMut) -> Result<()> {
    let tag = nbt::read(c)?.ok_or_else(|| anyhow::anyhow!("Missing text component"))?;
    validate(&tag, 0)?;
    nbt::write(out, &tag);
    Ok(())
}
pub fn translate(input: &[u8]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    let source = read_varint(&mut c)?;
    let target = match source {
        0x7c => 0x77,
        0x7d => 0x78,
        0x20 => 0x20,
        _ => anyhow::bail!("Not a UI packet"),
    };
    let mut out = packet(target);
    component(&mut c, &mut out)?;
    match source {
        0x7d => component(&mut c, &mut out)?,
        0x7c => {
            ensure!(c.has_remaining(), "Missing overlay flag");
            let b = c.get_u8();
            ensure!(b <= 1, "Invalid overlay flag");
            out.put_u8(b)
        }
        _ => {}
    }
    ensure!(!c.has_remaining(), "Trailing UI bytes");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_chat() {
        let mut p = packet(0x7c);
        text(&mut p, "Hello");
        p.put_u8(0);
        let out = translate(&p).unwrap();
        assert_eq!(out[0], 0x77);
        assert_eq!(&out[1..], &p[1..]);
    }
    #[test]
    fn tab() {
        let mut p = packet(0x7d);
        text(&mut p, "Server");
        text(&mut p, "Footer");
        assert_eq!(translate(&p).unwrap()[0], 0x78);
    }
    #[test]
    fn styled_text() {
        let mut p = packet(0x20);
        nbt::write(
            &mut p,
            &Tag::Compound(vec![
                (b"text".to_vec(), Tag::String(b"Bye".to_vec())),
                (b"bold".to_vec(), Tag::Byte(1)),
            ]),
        );
        assert_eq!(translate(&p).unwrap(), p);
    }
    #[test]
    fn unknown_semantics_rejected() {
        let mut p = packet(0x20);
        nbt::write(
            &mut p,
            &Tag::Compound(vec![
                (b"text".to_vec(), Tag::String(vec![])),
                (b"hover_event".to_vec(), Tag::Compound(vec![])),
            ]),
        );
        assert!(translate(&p).is_err());
    }
    #[test]
    fn truncated() {
        assert!(translate(&[0x7c, 8, 0, 0]).is_err());
    }
}
