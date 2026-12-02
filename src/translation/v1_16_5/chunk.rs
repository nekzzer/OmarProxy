
use super::{
    data::Data,
    io::{self, R},
    text,
};
use crate::protocol::{nbt, nbt::Tag, packet, write_varint};
use anyhow::{ensure, Result};
use bytes::{BufMut, BytesMut};

pub const SECTIONS: usize = 16;

pub fn light(r: &mut R) -> Result<(i32, i32, BytesMut)> {
    let x = r.varint()?;
    let z = r.varint()?;
    r.bool()?;
    let masks = [r.varint()?, r.varint()?, r.varint()?, r.varint()?].map(|m| m as u32 as u64);
    let mut out = BytesMut::new();
    for m in masks {
        io::bitset(&mut out, m);
    }
    for mask in [masks[0], masks[1]] {
        let count = mask.count_ones() as usize;
        write_varint(&mut out, count as i32);
        for _ in 0..count {
            let n = r.len(4096)?;
            write_varint(&mut out, n as i32);
            out.extend_from_slice(r.take(n)?);
        }
    }
    Ok((x, z, out))
}

pub fn empty_light() -> BytesMut {
    let mut out = BytesMut::new();
    for _ in 0..6 {
        write_varint(&mut out, 0);
    }
    out
}

fn ceil_log2(n: usize) -> u32 {
    usize::BITS - (n.max(1) - 1).leading_zeros()
}

fn read_section(r: &mut R, d: &Data) -> Result<Vec<u32>> {
    r.i16()?;
    let bits = r.u8()? as u32;
    ensure!((1..=32).contains(&bits), "Invalid section bits {bits}");
    let palette = if bits <= 8 {
        let n = r.len(4096)?;
        let mut p = Vec::with_capacity(n);
        for _ in 0..n {
            p.push(d.state(r.varint()?) as u32);
        }
        Some(p)
    } else {
        None
    };
    let longs = r.len(4096)?;
    let raw = r.take(longs * 8)?;
    let per = (64 / bits) as usize;
    ensure!(longs * per >= 4096, "Short section data");
    let mask = (1u64 << bits) - 1;
    let mut out = Vec::with_capacity(4096);
    for i in 0..4096 {
        let w = i / per;
        let word = u64::from_be_bytes(raw[w * 8..w * 8 + 8].try_into()?);
        let v = (word >> ((i % per) as u32 * bits)) & mask;
        out.push(match &palette {
            Some(p) => p.get(v as usize).copied().unwrap_or(0),
            None => d.state(v as i32) as u32,
        });
    }
    Ok(out)
}

fn container(b: &mut BytesMut, values: &[u32], min_bits: u32, max_indirect: u32, global: u32) {
    let mut palette: Vec<u32> = Vec::new();
    for &v in values {
        if !palette.contains(&v) {
            palette.push(v);
            if palette.len() > 1 << max_indirect {
                break;
            }
        }
    }
    if palette.len() == 1 {
        b.put_u8(0);
        write_varint(b, palette[0] as i32);
        return;
    }
    let (bits, indices): (u32, Vec<u64>) = if palette.len() <= 1 << max_indirect {
        let bits = ceil_log2(palette.len()).max(min_bits);
        b.put_u8(bits as u8);
        write_varint(b, palette.len() as i32);
        for &p in &palette {
            write_varint(b, p as i32);
        }
        (
            bits,
            values
                .iter()
                .map(|v| palette.iter().position(|p| p == v).unwrap_or(0) as u64)
                .collect(),
        )
    } else {
        b.put_u8(global as u8);
        (global, values.iter().map(|&v| u64::from(v)).collect())
    };
    let per = (64 / bits) as usize;
    for chunk in indices.chunks(per) {
        let mut word = 0u64;
        for (i, v) in chunk.iter().enumerate() {
            word |= v << (i as u32 * bits);
        }
        b.put_u64(word);
    }
}

fn get<'a>(fields: &'a [(Vec<u8>, Tag)], key: &str) -> Option<&'a Tag> {
    fields.iter().find(|(k, _)| k == key.as_bytes()).map(|(_, v)| v)
}

fn str_of(t: Option<&Tag>) -> Option<String> {
    match t {
        Some(Tag::String(s)) => Some(text::from_mutf8(s)),
        _ => None,
    }
}

fn compound(fields: Vec<(&str, Tag)>) -> Tag {
    Tag::Compound(fields.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect())
}

fn component_compound(json: &str) -> Tag {
    match text::json(json) {
        Tag::String(s) => Tag::Compound(vec![(b"text".to_vec(), Tag::String(s))]),
        t => t,
    }
}

pub fn block_entity_nbt(id: &str, tag: Tag) -> Tag {
    let Tag::Compound(mut fields) = tag else {
        return tag;
    };
    fields.retain(|(k, _)| !matches!(k.as_slice(), b"x" | b"y" | b"z" | b"id" | b"keepPacked"));
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    if id == "sign" {
        let lines: Vec<Tag> = (1..=4)
            .map(|i| {
                str_of(get(&fields, &format!("Text{i}")))
                    .map_or_else(|| component_compound("\"\""), |t| component_compound(&t))
            })
            .collect();
        let color = str_of(get(&fields, "Color")).unwrap_or_else(|| "black".into());
        let side = |messages: Vec<Tag>, color: &str| {
            compound(vec![
                ("messages", Tag::List(10, messages)),
                ("color", text::s(color)),
                ("has_glowing_text", Tag::Byte(0)),
            ])
        };
        let blank = (0..4).map(|_| component_compound("\"\"")).collect();
        return compound(vec![
            ("front_text", side(lines, &color)),
            ("back_text", side(blank, "black")),
            ("is_waxed", Tag::Byte(0)),
        ]);
    }
    if id == "skull" {
        if let Some(Tag::Compound(owner)) = get(&fields, "SkullOwner").cloned() {
            let mut profile = Vec::new();
            if let Some(t @ Tag::String(_)) = get(&owner, "Name") {
                profile.push((b"name".to_vec(), t.clone()));
            }
            if let Some(t @ Tag::Ints(_)) = get(&owner, "Id") {
                profile.push((b"id".to_vec(), t.clone()));
            }
            let mut properties = Vec::new();
            if let Some(Tag::Compound(props)) = get(&owner, "Properties") {
                for (name, values) in props {
                    if let Tag::List(_, values) = values {
                        for v in values {
                            if let Tag::Compound(v) = v {
                                let mut p = vec![(b"name".to_vec(), Tag::String(name.clone()))];
                                if let Some(t) = get(v, "Value") {
                                    p.push((b"value".to_vec(), t.clone()));
                                }
                                if let Some(t) = get(v, "Signature") {
                                    p.push((b"signature".to_vec(), t.clone()));
                                }
                                properties.push(Tag::Compound(p));
                            }
                        }
                    }
                }
            }
            if !properties.is_empty() {
                profile.push((b"properties".to_vec(), Tag::List(10, properties)));
            }
            fields.retain(|(k, _)| k != b"SkullOwner");
            fields.push((b"profile".to_vec(), Tag::Compound(profile)));
        }
    }
    Tag::Compound(fields)
}

pub enum Chunk {
    Full { x: i32, z: i32, packet: BytesMut },
    Partial(Vec<BytesMut>),
}

pub fn convert(
    r: &mut R,
    d: &Data,
    biomes: &[i32],
    light: impl FnOnce(i32, i32) -> BytesMut,
) -> Result<Chunk> {
    let x = r.i32()?;
    let z = r.i32()?;
    let full = r.bool()?;
    let mask = r.varint()? as u32;
    let heightmaps = r.legacy_nbt()?;
    let biome_ids = if full {
        let n = r.len(1024)?;
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            let id = r.varint()?;
            v.push(
                biomes
                    .get(id as usize)
                    .copied()
                    .unwrap_or_else(|| d.biome("plains")) as u32,
            );
        }
        v
    } else {
        Vec::new()
    };
    let size = r.len(2 << 20)?;
    let mut data = R::new(r.take(size)?);
    let mut sections: Vec<Option<Vec<u32>>> = vec![None; SECTIONS];
    for (i, section) in sections.iter_mut().enumerate() {
        if mask & (1 << i) != 0 {
            *section = Some(read_section(&mut data, d)?);
        }
    }
    let entity_count = r.len(65536)?;
    let mut entities = Vec::with_capacity(entity_count);
    for _ in 0..entity_count {
        if let Some(t) = r.legacy_nbt()? {
            entities.push(t);
        }
    }

    if !full {
        let mut out = Vec::new();
        for (sy, section) in sections.iter().enumerate() {
            let Some(states) = section else { continue };
            let mut b = packet(0x52);
            let pos = ((i64::from(x) & 0x3fffff) << 42)
                | ((i64::from(z) & 0x3fffff) << 20)
                | (sy as i64 & 0xfffff);
            b.put_i64(pos);
            write_varint(&mut b, 4096);
            for (i, &s) in states.iter().enumerate() {
                let (lx, ly, lz) = (i & 15, i >> 8, (i >> 4) & 15);
                io::varlong(&mut b, (i64::from(s) << 12) | (lx << 8 | lz << 4 | ly) as i64);
            }
            out.push(b);
        }
        return Ok(Chunk::Partial(out));
    }

    let mut b = packet(0x2c);
    b.put_i32(x);
    b.put_i32(z);
    let mut maps = Vec::new();
    if let Some(Tag::Compound(fields)) = &heightmaps {
        for (name, kind) in [("WORLD_SURFACE", 1), ("MOTION_BLOCKING", 4)] {
            if let Some(Tag::Longs(v)) = get(fields, name) {
                maps.push((kind, v.clone()));
            }
        }
    }
    write_varint(&mut b, maps.len() as i32);
    for (kind, longs) in maps {
        write_varint(&mut b, kind);
        write_varint(&mut b, longs.len() as i32);
        for l in longs {
            b.put_i64(l);
        }
    }
    let mut body = BytesMut::new();
    for (sy, section) in sections.iter().enumerate() {
        match section {
            Some(states) => {
                let count = states.iter().filter(|&&s| !d.is_air(s)).count();
                body.put_i16(count as i16);
                container(&mut body, states, 4, 8, d.state_bits);
            }
            None => {
                body.put_i16(0);
                body.put_u8(0);
                write_varint(&mut body, 0);
            }
        }
        let cells: Vec<u32> = (0..64)
            .map(|i| {
                let (cx, cy, cz) = (i & 3, i >> 4, (i >> 2) & 3);
                let old = ((sy * 4 + cy) << 4) | (cz << 2) | cx;
                biome_ids.get(old).copied().unwrap_or(0)
            })
            .collect();
        container(&mut body, &cells, 1, 3, d.biome_bits);
    }
    write_varint(&mut b, body.len() as i32);
    b.extend_from_slice(&body);
    let mut converted = Vec::new();
    for t in entities {
        let Tag::Compound(fields) = &t else { continue };
        let int = |k: &str| match get(fields, k) {
            Some(Tag::Int(v)) => Some(*v),
            _ => None,
        };
        let (Some(ex), Some(ey), Some(ez), Some(id)) =
            (int("x"), int("y"), int("z"), str_of(get(fields, "id")))
        else {
            continue;
        };
        let Some(kind) = d.id("block_entity_type", &id) else {
            continue;
        };
        converted.push((ex, ey, ez, kind, block_entity_nbt(&id, t.clone())));
    }
    write_varint(&mut b, converted.len() as i32);
    for (ex, ey, ez, kind, tag) in converted {
        b.put_u8((((ex & 15) << 4) | (ez & 15)) as u8);
        b.put_i16(ey as i16);
        write_varint(&mut b, kind);
        nbt::write(&mut b, &tag);
    }
    b.extend_from_slice(&light(x, z));
    Ok(Chunk::Full { x, z, packet: b })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn container_roundtrip_sizes() {
        let mut b = BytesMut::new();
        container(&mut b, &[5; 4096], 4, 8, 15);
        assert_eq!(&b[..], &[0, 5]);
        let values: Vec<u32> = (0..4096).map(|i| (i % 3) as u32).collect();
        let mut b = BytesMut::new();
        container(&mut b, &values, 4, 8, 15);
        assert_eq!(b.len(), 1 + 1 + 3 + 256 * 8);
        let values: Vec<u32> = (0..4096).map(|i| i as u32).collect();
        let mut b = BytesMut::new();
        container(&mut b, &values, 4, 8, 15);
        assert_eq!(b[0], 15);
        assert_eq!(b.len(), 1 + (4096usize).div_ceil(4) * 8);
    }
    #[test]
    fn sign_text() {
        let tag = compound(vec![
            ("id", text::s("minecraft:sign")),
            ("Text1", text::s(r#"{"text":"Hello"}"#)),
            ("x", Tag::Int(1)),
        ]);
        let Tag::Compound(f) = block_entity_nbt("minecraft:sign", tag) else { panic!() };
        assert!(get(&f, "front_text").is_some());
        assert!(get(&f, "x").is_none());
    }
}
