use crate::{
    nbt::{self, Tag},
    protocol::*,
    translate_1_21_4::sections,
};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
pub fn translate(input: &[u8], section_count: usize, biomes: &[i32]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    ensure!(read_varint(&mut c)? == 0x28, "Expected 1.21.4 chunk packet");
    ensure!(c.remaining() >= 8, "Missing chunk coordinates");
    let mut out = packet(0x2c);
    out.put_i32(c.get_i32());
    out.put_i32(c.get_i32());
    let heightmaps = nbt::read(&mut c)?.ok_or_else(|| anyhow::anyhow!("Missing heightmaps"))?;
    let Tag::Compound(entries) = heightmaps else {
        anyhow::bail!("Heightmaps must be compound")
    };
    write_varint(&mut out, entries.len() as i32);
    let mut seen = std::collections::HashSet::new();
    for (name, value) in entries {
        let id = match name.as_slice() {
            b"WORLD_SURFACE_WG" => 0,
            b"WORLD_SURFACE" => 1,
            b"OCEAN_FLOOR_WG" => 2,
            b"OCEAN_FLOOR" => 3,
            b"MOTION_BLOCKING" => 4,
            b"MOTION_BLOCKING_NO_LEAVES" => 5,
            _ => anyhow::bail!("Unknown heightmap"),
        };
        ensure!(seen.insert(id), "Duplicate heightmap");
        let Tag::Longs(longs) = value else {
            anyhow::bail!("Heightmap must be long array")
        };
        let height = section_count
            .checked_mul(16)
            .ok_or_else(|| anyhow::anyhow!("Invalid height"))?;
        ensure!(height > 0 && height <= 1024, "Invalid world height");
        let bits = (usize::BITS - height.leading_zeros()) as usize;
        ensure!(
            longs.len() == 256usize.div_ceil(64 / bits),
            "Invalid heightmap length"
        );
        write_varint(&mut out, id);
        write_varint(&mut out, longs.len() as i32);
        for x in longs {
            out.put_i64(x)
        }
    }
    let len = read_varint(&mut c)?;
    ensure!(
        len >= 0 && len as usize <= c.remaining(),
        "Invalid section data length"
    );
    let start = c.position() as usize;
    let converted = sections(&input[start..start + len as usize], section_count, biomes)?;
    c.set_position((start + len as usize) as u64);
    write_varint(&mut out, converted.len() as i32);
    out.extend_from_slice(&converted);
    let entities = read_varint(&mut c)?;
    ensure!(
        entities == 0,
        "Block entities require NBT/item translation; refusing raw forwarding"
    );
    write_varint(&mut out, 0);

    let light_start = c.position() as usize;
    for _ in 0..4 {
        let count = read_varint(&mut c)?;
        ensure!((0..=2).contains(&count), "Invalid light mask length");
        ensure!(c.remaining() >= count as usize * 8, "Truncated mask");
        c.advance(count as usize * 8);
    }
    for _ in 0..2 {
        let count = read_varint(&mut c)?;
        ensure!(
            count >= 0 && count as usize <= section_count + 2,
            "Invalid light array count"
        );
        for _ in 0..count {
            ensure!(read_varint(&mut c)? == 2048, "Invalid light array size");
            ensure!(c.remaining() >= 2048, "Truncated light array");
            c.advance(2048);
        }
    }
    ensure!(!c.has_remaining(), "Trailing chunk bytes");
    out.extend_from_slice(&input[light_start..]);
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> BytesMut {
        let mut b = packet(0x28);
        b.put_i32(-1);
        b.put_i32(2);
        nbt::write(&mut b, &Tag::Compound(vec![]));
        write_varint(&mut b, 8);
        b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&[0; 7]);
        b
    }
    #[test]
    fn translates_empty_chunk() {
        let input = fixture();
        let result = translate(&input, 1, &[40]).unwrap();
        let mut c = Cursor::new(result.as_ref());
        assert_eq!(read_varint(&mut c).unwrap(), 0x2c);
        assert_eq!(c.get_i32(), -1);
        assert_eq!(c.get_i32(), 2);
        assert_eq!(read_varint(&mut c).unwrap(), 0);
        assert_eq!(read_varint(&mut c).unwrap(), 6);
    }
    #[test]
    fn rejects_truncation() {
        let mut input = fixture();
        input.truncate(input.len() - 1);
        assert!(translate(&input, 1, &[40]).is_err());
    }
    #[test]
    fn rejects_unconverted_block_entities() {
        let mut input = fixture();
        let index = input.len() - 7;
        input[index] = 1;
        assert!(translate(&input, 1, &[40]).is_err());
    }
}
