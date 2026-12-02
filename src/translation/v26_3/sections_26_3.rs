use crate::{protocol::*, translate_1_21_4::map_id};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
pub fn sections(input: &[u8], count: usize, blocks: &[i32], biomes: &[i32]) -> Result<BytesMut> {
    ensure!((1..=64).contains(&count), "Invalid section count");
    let mut c = Cursor::new(input);
    let mut out = BytesMut::new();
    for _ in 0..count {
        ensure!(c.remaining() >= 4, "Missing section counts");
        let nonempty = c.get_u16();
        let fluid = c.get_u16();
        ensure!(nonempty <= 4096 && fluid <= 4096, "Invalid section counts");
        out.put_u16(nonempty);
        palette(&mut c, &mut out, 4096, 4, 8, 15, blocks)?;
        let max = biomes.iter().copied().max().unwrap_or(0).max(0) as u32;
        let width = (32 - max.leading_zeros()).max(4) as u8;
        palette(&mut c, &mut out, 64, 1, 3, width, biomes)?;
    }
    ensure!(!c.has_remaining(), "Trailing section bytes");
    Ok(out)
}
fn palette(
    c: &mut Cursor<&[u8]>,
    out: &mut BytesMut,
    size: usize,
    min: u8,
    max: u8,
    direct: u8,
    map: &[i32],
) -> Result<()> {
    ensure!(c.has_remaining(), "Missing palette width");
    let bits = c.get_u8();
    ensure!(bits <= 32, "Invalid palette width");
    if bits == 0 {
        let value = map_id(map, read_varint(c)?)?;
        out.put_u8(0);
        write_varint(out, value);
        return Ok(());
    }
    ensure!(bits >= min, "Palette below minimum width");
    let mut entries = Vec::new();
    if bits <= max {
        let n = read_varint(c)?;
        ensure!(
            n > 0 && n as usize <= 1usize << bits,
            "Invalid palette size"
        );
        for _ in 0..n {
            entries.push(map_id(map, read_varint(c)?)?);
        }
    }
    let per = 64 / usize::from(bits);
    let words = size.div_ceil(per);
    ensure!(c.remaining() >= words * 8, "Truncated palette data");
    let data = (0..words).map(|_| c.get_u64()).collect::<Vec<_>>();
    let mask = (1u64 << bits) - 1;
    if bits <= max {
        for i in 0..size {
            ensure!(
                ((data[i / per] >> ((i % per) * usize::from(bits))) & mask) < entries.len() as u64,
                "Invalid palette index"
            );
        }
        out.put_u8(bits);
        write_varint(out, entries.len() as i32);
        for id in entries {
            write_varint(out, id)
        }
        for word in data {
            out.put_u64(word)
        }
    } else {
        ensure!((1..=32).contains(&direct), "Invalid target width");
        let new_per = 64 / usize::from(direct);
        let mut packed = vec![0u64; size.div_ceil(new_per)];
        for i in 0..size {
            let old = ((data[i / per] >> ((i % per) * usize::from(bits))) & mask) as i32;
            let new = map_id(map, old)? as u64;
            ensure!(new < (1u64 << direct), "Target palette overflow");
            packed[i / new_per] |= new << ((i % new_per) * usize::from(direct));
        }
        out.put_u8(direct);
        for word in packed {
            out.put_u64(word)
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fluid_count_removed() {
        assert_eq!(
            &sections(&[0, 0, 0, 0, 0, 0, 0, 0], 1, &[0], &[40]).unwrap()[..],
            &[0, 0, 0, 0, 0, 40]
        );
    }
    #[test]
    fn all_truncations_fail() {
        let p = [0, 0, 0, 0, 0, 0, 0, 0];
        for i in 0..p.len() {
            assert!(sections(&p[..i], 1, &[0], &[0]).is_err());
        }
    }
    #[test]
    fn unrepresentable_block_fails() {
        assert!(sections(&[0, 1, 0, 0, 0, 0, 0, 0], 1, &[-1], &[0]).is_err());
    }
    #[test]
    fn global_repacked() {
        let mut input = BytesMut::new();
        input.put_u8(9);
        for _ in 0..4096usize.div_ceil(7) {
            input.put_u64(0);
        }
        let mut out = BytesMut::new();
        palette(
            &mut Cursor::new(input.as_ref()),
            &mut out,
            4096,
            4,
            8,
            15,
            &[100],
        )
        .unwrap();
        assert_eq!(out.len(), 8193);
        let word = u64::from_be_bytes(out[1..9].try_into().unwrap());
        for shift in [0, 15, 30, 45] {
            assert_eq!((word >> shift) & 32767, 100)
        }
    }
}
