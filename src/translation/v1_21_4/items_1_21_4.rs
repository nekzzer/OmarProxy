use crate::{
    nbt,
    protocol::*,
    translate_1_21_4::{map_id, mappings},
};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
fn boolean(c: &mut Cursor<&[u8]>) -> Result<bool> {
    ensure!(c.has_remaining(), "Missing boolean");
    let n = c.get_u8();
    ensure!(n <= 1, "Invalid boolean");
    Ok(n == 1)
}
fn count(c: &mut Cursor<&[u8]>) -> Result<usize> {
    let n = read_varint(c)?;
    ensure!((0..=4096).contains(&n), "Invalid component count");
    Ok(n as usize)
}
fn copy_nbt(c: &mut Cursor<&[u8]>, out: &mut BytesMut) -> Result<()> {
    let tag = nbt::read(c)?.ok_or_else(|| anyhow::anyhow!("Missing component NBT"))?;
    nbt::write(out, &tag);
    Ok(())
}
fn component_id(old: i32) -> Result<i32> {
    Ok(match old {
        0..=4 => old,
        5 => 6,
        6 => 9,
        7 => 10,
        8 => 11,
        9 => 12,
        10 => 13,
        17 => 19,
        18 => 20,
        19 => 21,
        20 => 22,
        21 => 23,
        23 => 25,
        24 => 26,
        25 => 27,
        27 => 31,
        30 => 34,
        31 => 35,
        33 => 41,
        34 => 42,
        35 => 43,
        36 => 44,
        38 => 46,
        39 => 47,
        40 => 48,
        51 => 61,
        58 => 69,
        60 => 71,
        _ => anyhow::bail!("Unsupported component {old}"),
    })
}

pub fn slot(c: &mut Cursor<&[u8]>, out: &mut BytesMut, enchantments: &[i32]) -> Result<()> {
    let converted = slot_inner(c, enchantments, 0)?;
    out.extend_from_slice(&converted);
    Ok(())
}
fn slot_inner(c: &mut Cursor<&[u8]>, ench: &[i32], depth: usize) -> Result<BytesMut> {
    ensure!(depth < 16, "Nested item limit");
    let amount = read_varint(c)?;
    ensure!((0..=127).contains(&amount), "Invalid item count");
    let mut out = BytesMut::new();
    write_varint(&mut out, amount);
    if amount == 0 {
        return Ok(out);
    }
    write_varint(&mut out, map_id(&mappings().items, read_varint(c)?)?);
    let added = count(c)?;
    let removed = count(c)?;
    let mut components = Vec::new();
    let mut hidden = Vec::new();
    let mut hide_all = false;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..added {
        let old = read_varint(c)?;
        ensure!(seen.insert(old), "Duplicate component");
        if old == 16 {
            hide_all = true;
            continue;
        }

        let new = component_id(old)?;
        let mut data = BytesMut::new();
        match old {
            0 | 5 | 6 | 20 => copy_nbt(c, &mut data)?,
            1 | 2 | 3 | 9 | 17 | 27 | 36 | 38 | 51 | 60 => write_varint(&mut data, read_varint(c)?),
            4 => {
                if !boolean(c)? {
                    hidden.push(new)
                }
            }
            7 | 25 | 31 | 58 => write_string(&mut data, &read_string(c, 32767)?),
            8 => {
                let n = count(c)?;
                write_varint(&mut data, n as i32);
                for _ in 0..n {
                    copy_nbt(c, &mut data)?
                }
            }
            10 | 33 => {
                let n = count(c)?;
                write_varint(&mut data, n as i32);
                for _ in 0..n {
                    write_varint(&mut data, map_id(ench, read_varint(c)?)?);
                    write_varint(&mut data, read_varint(c)?)
                }
                if !boolean(c)? {
                    hidden.push(new)
                }
            }
            18 | 30 => {}
            19 => data.put_u8(u8::from(boolean(c)?)),
            21 => {
                write_varint(&mut data, read_varint(c)?);
                ensure!(c.remaining() >= 4, "Missing saturation");
                data.put_u32(c.get_u32());
                data.put_u8(u8::from(boolean(c)?));
            }
            23 => data.extend_from_slice(&slot_inner(c, ench, depth + 1)?),
            24 => {
                ensure!(c.remaining() >= 4, "Missing cooldown");
                data.put_u32(c.get_u32());
                let present = boolean(c)?;
                data.put_u8(u8::from(present));
                if present {
                    write_string(&mut data, &read_string(c, 32767)?)
                }
            }
            34 | 35 => {
                ensure!(c.remaining() >= 4, "Missing color");
                data.put_i32(c.get_i32());
                if old == 34 && !boolean(c)? {
                    hidden.push(new)
                }
            }
            39 | 40 => {
                let n = count(c)?;
                write_varint(&mut data, n as i32);
                for _ in 0..n {
                    data.extend_from_slice(&slot_inner(c, ench, depth + 1)?)
                }
            }
            _ => anyhow::bail!("Unsupported payload {old}"),
        }
        components.push((new, data));
    }
    let mut removals = Vec::new();
    for _ in 0..removed {
        let old = read_varint(c)?;
        ensure!(seen.insert(old), "Duplicate or conflicting removal");
        removals.push(component_id(old)?);
    }
    if hide_all || !hidden.is_empty() {
        let mut data = BytesMut::new();
        data.put_u8(u8::from(hide_all));
        write_varint(&mut data, hidden.len() as i32);
        for id in hidden {
            write_varint(&mut data, id)
        }
        components.push((18, data));
    }
    write_varint(&mut out, components.len() as i32);
    write_varint(&mut out, removals.len() as i32);
    for (id, data) in components {
        write_varint(&mut out, id);
        out.extend_from_slice(&data)
    }
    for id in removals {
        write_varint(&mut out, id)
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn convert(input: &[u8]) -> Result<BytesMut> {
        let mut out = BytesMut::new();
        slot(&mut Cursor::new(input), &mut out, &[3])?;
        Ok(out)
    }
    #[test]
    fn empty() {
        assert_eq!(&convert(&[0]).unwrap()[..], &[0]);
    }
    #[test]
    fn plain_item() {
        let out = convert(&[1, 1, 0, 0]).unwrap();
        let mut c = Cursor::new(out.as_ref());
        assert_eq!(read_varint(&mut c).unwrap(), 1);
        assert_eq!(read_varint(&mut c).unwrap(), mappings().items[1]);
    }
    #[test]
    fn unbreakable_tooltip() {
        let out = convert(&[1, 1, 1, 0, 4, 0]).unwrap();
        assert!(out.ends_with(&[2, 0, 4, 18, 0, 1, 4]));
    }
    #[test]
    fn unknown_is_error() {
        assert!(convert(&[1, 1, 1, 0, 127]).is_err());
    }
    #[test]
    fn enchantments_translate() {
        let out = convert(&[1, 1, 1, 0, 10, 1, 0, 2, 1]).unwrap();
        assert!(out.ends_with(&[13, 1, 3, 2]));
    }
    #[test]
    fn truncated() {
        assert!(convert(&[1, 1, 1, 0, 4]).is_err());
    }
}
