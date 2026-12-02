use crate::protocol::*;
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::{io::Cursor, sync::OnceLock};

pub struct Mappings {
    pub blocks: Vec<i32>,
    pub items: Vec<i32>,
}
pub fn mappings() -> &'static Mappings {
    static DATA: OnceLock<Mappings> = OnceLock::new();
    DATA.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../assets/mappings-1.21.4.json"))
                .expect("embedded mappings");
        let row = &data["1.21.4->1.21.11"];
        let array = |name: &str| {
            row[name]
                .as_array()
                .expect("mapping array")
                .iter()
                .map(|n| n.as_i64().expect("id") as i32)
                .collect()
        };
        Mappings {
            blocks: array("blocks"),
            items: array("items"),
        }
    })
}
pub fn map_id(table: &[i32], old: i32) -> Result<i32> {
    ensure!(old >= 0, "Negative registry ID");
    let id = *table
        .get(old as usize)
        .ok_or_else(|| anyhow::anyhow!("Unknown registry ID {old}"))?;
    ensure!(id >= 0, "Registry ID {old} has no exact target equivalent");
    Ok(id)
}

pub fn sections(input: &[u8], count: usize, biomes: &[i32]) -> Result<BytesMut> {
    ensure!((1..=64).contains(&count), "Invalid section count");
    let mut c = Cursor::new(input);
    let mut out = BytesMut::new();
    for _ in 0..count {
        ensure!(c.remaining() >= 2, "Missing block count");
        let blocks = c.get_u16();
        ensure!(blocks <= 4096, "Invalid non-air block count");
        out.put_u16(blocks);
        container(&mut c, &mut out, 4096, 4, 8, 15, &mappings().blocks)?;
        container(
            &mut c,
            &mut out,
            64,
            1,
            3,
            bits_needed(biomes.iter().copied().max().unwrap_or(0)).max(4),
            biomes,
        )?;
    }
    ensure!(!c.has_remaining(), "Trailing section data");
    Ok(out)
}
fn bits_needed(n: i32) -> u8 {
    (32 - (n.max(0) as u32).leading_zeros()).max(1) as u8
}
fn container(
    c: &mut Cursor<&[u8]>,
    out: &mut BytesMut,
    size: usize,
    min: u8,
    max: u8,
    target_direct: u8,
    map: &[i32],
) -> Result<()> {
    ensure!(c.has_remaining(), "Missing palette bits");
    let bits = c.get_u8();
    ensure!(bits <= 32, "Invalid palette width");
    if bits == 0 {
        let value = map_id(map, read_varint(c)?)?;
        ensure!(read_varint(c)? == 0, "Single palette has data");
        out.put_u8(0);
        write_varint(out, value);
        return Ok(());
    }
    ensure!(bits >= min, "Invalid indirect palette width");
    let indirect = bits <= max;
    let mut palette = Vec::new();
    if indirect {
        let len = read_varint(c)?;
        ensure!(
            len > 0 && len as usize <= 1usize << bits,
            "Invalid palette size"
        );
        for _ in 0..len {
            palette.push(map_id(map, read_varint(c)?)?);
        }
    }
    let per_long = 64 / usize::from(bits);
    let words = size.div_ceil(per_long);
    ensure!(
        read_varint(c)? == words as i32,
        "Invalid packed array length"
    );
    ensure!(c.remaining() >= words * 8, "Truncated packed array");
    let data: Vec<u64> = (0..words).map(|_| c.get_u64()).collect();
    if indirect {
        let mask = (1u64 << bits) - 1;
        for i in 0..size {
            ensure!(
                ((data[i / per_long] >> ((i % per_long) * usize::from(bits))) & mask)
                    < palette.len() as u64,
                "Palette index out of bounds"
            );
        }
        out.put_u8(bits);
        write_varint(out, palette.len() as i32);
        for id in palette {
            write_varint(out, id);
        }
        for word in data {
            out.put_u64(word);
        }
    } else {
        out.put_u8(target_direct);
        let new_per_long = 64 / usize::from(target_direct);
        let mut packed = vec![0u64; size.div_ceil(new_per_long)];
        let mask = (1u64 << bits) - 1;
        for i in 0..size {
            let old = ((data[i / per_long] >> ((i % per_long) * usize::from(bits))) & mask) as i32;
            let new = map_id(map, old)? as u64;
            ensure!(new < (1u64 << target_direct), "Target palette overflow");
            packed[i / new_per_long] |= new << ((i % new_per_long) * usize::from(target_direct));
        }
        for word in packed {
            out.put_u64(word);
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_section() {
        assert_eq!(
            &sections(&[0, 0, 0, 0, 0, 0, 0, 0], 1, &[40]).unwrap()[..],
            &[0, 0, 0, 0, 0, 40]
        );
    }
    #[test]
    fn truncation() {
        assert!(sections(&[0, 0, 0], 1, &[0]).is_err());
    }
    #[test]
    fn unsupported_not_silently_air() {
        assert!(map_id(&[-1], 0).is_err());
        assert!(map_id(&[0], -1).is_err());
        assert!(map_id(&[0], 1).is_err());
    }
    #[test]
    fn registry_basics() {
        assert_eq!(map_id(&mappings().blocks, 0).unwrap(), 0);
        assert_eq!(map_id(&mappings().items, 0).unwrap(), 0);
    }
    #[test]
    fn direct_palette_is_repacked() {
        let mut input = BytesMut::new();
        input.put_u8(9);
        write_varint(&mut input, 4096usize.div_ceil(7) as i32);
        for _ in 0..4096usize.div_ceil(7) {
            input.put_u64(0);
        }
        let mut output = BytesMut::new();
        container(
            &mut Cursor::new(input.as_ref()),
            &mut output,
            4096,
            4,
            8,
            15,
            &[100],
        )
        .unwrap();
        assert_eq!(output[0], 15);
        assert_eq!(output.len(), 1 + 1024 * 8);
        let word = u64::from_be_bytes(output[1..9].try_into().unwrap());
        for shift in [0, 15, 30, 45] {
            assert_eq!((word >> shift) & 32767, 100);
        }
    }
    #[test]
    fn indirect_remaps_palette_and_removes_length() {
        let mut b = BytesMut::new();
        b.put_u16(4096);
        b.put_u8(4);
        write_varint(&mut b, 1);
        write_varint(&mut b, 1);
        write_varint(&mut b, 256);
        for _ in 0..256 {
            b.put_u64(0);
        }
        b.extend_from_slice(&[0, 0, 0]);
        let result = sections(&b, 1, &[40]).unwrap();
        assert_eq!(result.len(), b.len() - 3);
        assert_eq!(result[2], 4);
    }
}
