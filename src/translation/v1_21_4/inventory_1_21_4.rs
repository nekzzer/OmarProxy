use crate::{items_1_21_4, protocol::*};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
fn copy_varint(c: &mut Cursor<&[u8]>, out: &mut BytesMut) -> Result<()> {
    write_varint(out, read_varint(c)?);
    Ok(())
}
pub fn translate(input: &[u8], enchantments: &[i32]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    let id = read_varint(&mut c)?;
    let target = match id {
        0x13 => 0x12,
        0x15 => 0x14,
        0x5a => 0x5e,
        0x66 => 0x6a,
        _ => anyhow::bail!("Not a supported inventory packet"),
    };
    let mut out = packet(target);
    match id {
        0x13 => {
            copy_varint(&mut c, &mut out)?;
            copy_varint(&mut c, &mut out)?;
            let n = read_varint(&mut c)?;
            ensure!((0..=4096).contains(&n), "Invalid window size");
            write_varint(&mut out, n);
            for _ in 0..n {
                items_1_21_4::slot(&mut c, &mut out, enchantments)?;
            }
            items_1_21_4::slot(&mut c, &mut out, enchantments)?;
        }
        0x15 => {
            copy_varint(&mut c, &mut out)?;
            copy_varint(&mut c, &mut out)?;
            ensure!(c.remaining() >= 2, "Missing slot number");
            out.put_i16(c.get_i16());
            items_1_21_4::slot(&mut c, &mut out, enchantments)?;
        }
        0x66 => {
            copy_varint(&mut c, &mut out)?;
            items_1_21_4::slot(&mut c, &mut out, enchantments)?;
        }
        0x5a => items_1_21_4::slot(&mut c, &mut out, enchantments)?,
        _ => unreachable!(),
    }
    ensure!(!c.has_remaining(), "Trailing inventory data");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_window() {
        assert_eq!(
            &translate(&[0x13, 0, 1, 2, 0, 0, 0], &[]).unwrap()[..],
            &[0x12, 0, 1, 2, 0, 0, 0]
        );
    }
    #[test]
    fn clear_slot() {
        assert_eq!(
            &translate(&[0x15, 0, 1, 0, 5, 0], &[]).unwrap()[..],
            &[0x14, 0, 1, 0, 5, 0]
        );
    }
    #[test]
    fn cursor_and_player_slot() {
        assert_eq!(&translate(&[0x5a, 0], &[]).unwrap()[..], &[0x5e, 0]);
        assert_eq!(&translate(&[0x66, 7, 0], &[]).unwrap()[..], &[0x6a, 7, 0]);
    }
    #[test]
    fn errors_are_not_partial_packets() {
        for p in [
            &[0x13, 0, 0, 2, 0][..],
            &[0x5a, 0, 99],
            &[0x15, 0, 1, 0],
            &[0x5a, 1, 1, 1, 0, 127],
        ] {
            assert!(translate(p, &[]).is_err());
        }
    }
}
