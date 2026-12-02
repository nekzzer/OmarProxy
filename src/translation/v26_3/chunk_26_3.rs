use crate::{protocol::*, sections_26_3};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
fn count(c: &mut Cursor<&[u8]>, max: usize) -> Result<usize> {
    let n = read_varint(c)?;
    ensure!(n >= 0 && n as usize <= max, "Invalid chunk array length");
    Ok(n as usize)
}
pub fn translate(
    input: &[u8],
    section_count: usize,
    blocks: &[i32],
    biomes: &[i32],
) -> Result<BytesMut> {
    ensure!((1..=64).contains(&section_count), "Invalid section count");
    let mut c = Cursor::new(input);
    ensure!(read_varint(&mut c)? == 0x2e, "Expected 777 chunk packet");
    ensure!(c.remaining() >= 8, "Missing chunk coordinates");
    let mut out = packet(0x2c);
    out.put_i32(c.get_i32());
    out.put_i32(c.get_i32());
    let maps = count(&mut c, 6)?;
    write_varint(&mut out, maps as i32);
    let mut seen = std::collections::HashSet::new();
    let bits = usize::BITS - (section_count * 16).leading_zeros();
    let expected = 256usize.div_ceil(64 / bits as usize);
    for _ in 0..maps {
        let kind = read_varint(&mut c)?;
        ensure!(
            (0..=5).contains(&kind) && seen.insert(kind),
            "Invalid heightmap type"
        );
        write_varint(&mut out, kind);
        let n = count(&mut c, 256)?;
        ensure!(n == expected, "Heightmap geometry mismatch");
        ensure!(c.remaining() >= n * 8, "Truncated heightmap");
        write_varint(&mut out, n as i32);
        for _ in 0..n {
            out.put_u64(c.get_u64());
        }
    }
    let len = count(&mut c, 2_097_151)?;
    ensure!(c.remaining() >= len, "Truncated sections");
    let start = c.position() as usize;
    let converted =
        sections_26_3::sections(&input[start..start + len], section_count, blocks, biomes)?;
    c.advance(len);
    write_varint(&mut out, converted.len() as i32);
    out.extend_from_slice(&converted);
    ensure!(
        read_varint(&mut c)? == 0,
        "Block entities require NBT conversion"
    );
    write_varint(&mut out, 0);
    let light_start = c.position() as usize;
    let max_words = (section_count + 2).div_ceil(64);
    let mut mask_counts = [0usize; 4];
    for total in &mut mask_counts {
        let n = count(&mut c, max_words)?;
        ensure!(c.remaining() >= n * 8, "Truncated light mask");
        for word in 0..n {
            let value = c.get_u64();
            let available = (section_count + 2 - word * 64).min(64);
            if available < 64 {
                ensure!(value >> available == 0, "Light mask outside world");
            }
            *total += value.count_ones() as usize;
        }
    }
    for expected in &mask_counts[..2] {
        let n = count(&mut c, section_count + 2)?;
        ensure!(n == *expected, "Light mask/array count mismatch");
        for _ in 0..n {
            ensure!(read_varint(&mut c)? == 2048, "Invalid light array length");
            ensure!(c.remaining() >= 2048, "Truncated light data");
            c.advance(2048);
        }
    }
    ensure!(!c.has_remaining(), "Trailing chunk data");
    out.extend_from_slice(&input[light_start..]);
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> BytesMut {
        let mut p = packet(0x2e);
        p.put_i32(-3);
        p.put_i32(4);
        write_varint(&mut p, 0);
        write_varint(&mut p, 8);
        p.extend_from_slice(&[0; 8]);
        p.extend_from_slice(&[0; 7]);
        p
    }
    #[test]
    fn empty_chunk() {
        let p = translate(&fixture(), 1, &[0], &[40]).unwrap();
        assert_eq!(p[0], 0x2c);
        assert_eq!(p.len(), fixture().len() - 2);
        assert_eq!(&p[11..17], &[0, 0, 0, 0, 0, 40]);
    }
    #[test]
    fn every_truncation() {
        let p = fixture();
        for i in 0..p.len() {
            assert!(translate(&p[..i], 1, &[0], &[0]).is_err());
        }
    }
    #[test]
    fn unsupported_block_entity() {
        let mut p = fixture();
        let i = p.len() - 7;
        p[i] = 1;
        assert!(translate(&p, 1, &[0], &[0]).is_err());
    }
    #[test]
    fn light_arrays_match_masks() {
        let mut p = fixture();
        p.truncate(p.len() - 6);
        p.extend_from_slice(&[1]);
        p.put_u64(1);
        p.extend_from_slice(&[0, 0, 0, 0, 0]);
        assert!(translate(&p, 1, &[0], &[0]).is_err());
    }
}
