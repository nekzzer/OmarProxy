
use super::{data::Data, io::R};
use crate::protocol::{packet, write_string, write_varint};
use anyhow::{bail, Result};
use bytes::{BufMut, BytesMut};

pub fn convert(r: &mut R, d: &Data) -> Result<BytesMut> {
    let mut b = packet(0x10);
    let count = r.len(65536)?;
    write_varint(&mut b, count as i32);
    for _ in 0..count {
        let flags = r.u8()?;
        b.put_u8(flags & 0x1f);
        let children = r.len(65536)?;
        write_varint(&mut b, children as i32);
        for _ in 0..children {
            write_varint(&mut b, r.varint()?);
        }
        if flags & 0x08 != 0 {
            write_varint(&mut b, r.varint()?);
        }
        match flags & 3 {
            1 => write_string(&mut b, &r.string(32767)?),
            2 => {
                write_string(&mut b, &r.string(32767)?);
                let parser = r.string(32767)?;
                parser_properties(r, &parser, d, &mut b)?;
            }
            _ => {}
        }
        if flags & 0x10 != 0 {
            write_string(&mut b, &r.string(32767)?);
        }
    }
    write_varint(&mut b, r.varint()?);
    Ok(b)
}

pub fn empty() -> BytesMut {
    let mut b = packet(0x10);
    write_varint(&mut b, 1);
    b.put_u8(0);
    write_varint(&mut b, 0);
    write_varint(&mut b, 0);
    b
}

fn parser_properties(r: &mut R, parser: &str, d: &Data, b: &mut BytesMut) -> Result<()> {
    let id = |name: &str| {
        d.id("command_argument_type", name)
            .ok_or_else(|| anyhow::anyhow!("Unknown parser {name}"))
    };
    let resource = |b: &mut BytesMut, registry: &str| -> Result<()> {
        write_varint(b, id("resource")?);
        write_string(b, registry);
        Ok(())
    };
    match parser {
        "brigadier:double" | "brigadier:float" | "brigadier:integer" | "brigadier:long" => {
            write_varint(b, id(parser)?);
            let flags = r.u8()?;
            b.put_u8(flags);
            let width = match parser {
                "brigadier:double" | "brigadier:long" => 8,
                _ => 4,
            };
            for bit in [1, 2] {
                if flags & bit != 0 {
                    b.extend_from_slice(r.take(width)?);
                }
            }
        }
        "brigadier:string" => {
            write_varint(b, id(parser)?);
            write_varint(b, r.varint()?);
        }
        "minecraft:entity" | "minecraft:score_holder" => {
            write_varint(b, id(parser)?);
            b.put_u8(r.u8()?);
        }
        "minecraft:mob_effect" => resource(b, "minecraft:mob_effect")?,
        "minecraft:item_enchantment" => resource(b, "minecraft:enchantment")?,
        "minecraft:entity_summon" => resource(b, "minecraft:entity_type")?,
        "minecraft:time" => {
            write_varint(b, id(parser)?);
            b.put_i32(0);
        }
        "minecraft:nbt" => write_varint(b, id("nbt_compound_tag")?),
        _ if parser.starts_with("brigadier:") || parser.starts_with("minecraft:") => {
            match d.id("command_argument_type", parser) {
                Some(i) => write_varint(b, i),
                None => {
                    write_varint(b, id("brigadier:string")?);
                    write_varint(b, 0);
                }
            }
        }
        _ => bail!("Unknown command parser {parser}"),
    }
    Ok(())
}
