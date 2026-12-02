
use super::{data::Data, io::R, text};
use crate::protocol::{nbt::Tag, write_varint};
use anyhow::Result;
use bytes::{BufMut, BytesMut};

pub struct Slot {
    pub id: i32,
    pub count: i8,
    pub tag: Option<Tag>,
}

pub fn read(r: &mut R) -> Result<(Option<Slot>, Vec<u8>)> {
    let start = r.remaining();
    let snapshot = r.rest_preview();
    if !r.bool()? {
        return Ok((None, vec![0]));
    }
    let id = r.varint()?;
    let count = r.i8()?;
    let tag = r.legacy_nbt()?;
    let used = start - r.remaining();
    Ok((Some(Slot { id, count, tag }), snapshot[..used].to_vec()))
}

fn get<'a>(t: &'a Tag, key: &str) -> Option<&'a Tag> {
    match t {
        Tag::Compound(f) => f.iter().find(|(k, _)| k == key.as_bytes()).map(|(_, v)| v),
        _ => None,
    }
}

fn string(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(text::from_mutf8(s)),
        _ => None,
    }
}

pub fn write(b: &mut BytesMut, slot: Option<&Slot>, d: &Data) {
    let Some(slot) = slot.filter(|s| s.count > 0) else {
        write_varint(b, 0);
        return;
    };
    write_varint(b, i32::from(slot.count));
    write_varint(b, d.item(slot.id));
    let mut components: Vec<(i32, BytesMut)> = Vec::new();
    if let Some(tag) = &slot.tag {
        let display = get(tag, "display");
        if let Some(name) = display.and_then(|t| get(t, "Name")).and_then(string) {
            if let Some(id) = d.id("data_component_type", "custom_name") {
                let mut c = BytesMut::new();
                crate::protocol::nbt::write(&mut c, &text::json(&name));
                components.push((id, c));
            }
        }
        if let Some(Tag::List(_, lines)) = display.and_then(|t| get(t, "Lore")) {
            if let Some(id) = d.id("data_component_type", "lore") {
                let mut c = BytesMut::new();
                let lines: Vec<_> = lines.iter().filter_map(string).take(256).collect();
                write_varint(&mut c, lines.len() as i32);
                for line in lines {
                    crate::protocol::nbt::write(&mut c, &text::json(&line));
                }
                components.push((id, c));
            }
        }
        if let Some(Tag::Int(color)) = display.and_then(|t| get(t, "color")) {
            if let Some(id) = d.id("data_component_type", "dyed_color") {
                let mut c = BytesMut::new();
                c.put_i32(*color);
                components.push((id, c));
            }
        }
        let enchanted = ["Enchantments", "StoredEnchantments"]
            .iter()
            .any(|k| matches!(get(tag, k), Some(Tag::List(_, l)) if !l.is_empty()));
        if enchanted {
            if let Some(id) = d.id("data_component_type", "enchantment_glint_override") {
                let mut c = BytesMut::new();
                c.put_u8(1);
                components.push((id, c));
            }
        }
        if let Some(Tag::Int(damage)) = get(tag, "Damage") {
            if *damage > 0 {
                if let Some(id) = d.id("data_component_type", "damage") {
                    let mut c = BytesMut::new();
                    write_varint(&mut c, *damage);
                    components.push((id, c));
                }
            }
        }
    }
    write_varint(b, components.len() as i32);
    write_varint(b, 0);
    for (id, data) in components {
        write_varint(b, id);
        b.extend_from_slice(&data);
    }
}

pub fn back(r: &mut R, d: &Data, b: &mut BytesMut) -> Result<()> {
    let count = r.varint()?;
    if count <= 0 {
        b.put_u8(0);
        return Ok(());
    }
    let id = r.varint()?;
    b.put_u8(1);
    write_varint(b, d.item_back(id));
    b.put_i8(count.clamp(1, 127) as i8);
    b.put_u8(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_item() {
        let d = super::super::data::get().unwrap();
        let tag = Tag::Compound(vec![(
            b"display".to_vec(),
            Tag::Compound(vec![(b"Name".to_vec(), text::s(r#"{"text":"Menu"}"#))]),
        )]);
        let mut raw = BytesMut::new();
        raw.put_u8(1);
        write_varint(&mut raw, 1);
        raw.put_i8(3);
        super::super::io::legacy_nbt(&mut raw, Some(&tag));
        let mut r = R::new(&raw);
        let (slot, bytes) = read(&mut r).unwrap();
        assert_eq!(bytes, raw.to_vec());
        let mut out = BytesMut::new();
        write(&mut out, slot.as_ref(), d);
        assert_eq!(&out[..2], &[3, 1]);
        assert_eq!(out[2], 1, "one component");
        assert!(out.windows(4).any(|w| w == b"Menu"));
    }
}
