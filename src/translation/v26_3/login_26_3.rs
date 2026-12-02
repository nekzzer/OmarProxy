use crate::{protocol::*, translate_1_21_4::map_id};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
fn boolean(c: &mut Cursor<&[u8]>, out: &mut BytesMut) -> Result<()> {
    ensure!(c.has_remaining(), "Missing bool");
    let b = c.get_u8();
    ensure!(b <= 1, "Invalid bool");
    out.put_u8(b);
    Ok(())
}
fn string(c: &mut Cursor<&[u8]>, out: &mut BytesMut) -> Result<()> {
    write_string(out, &read_string(c, 32767)?);
    Ok(())
}
fn integer(c: &mut Cursor<&[u8]>, out: &mut BytesMut) -> Result<()> {
    write_varint(out, read_varint(c)?);
    Ok(())
}
pub fn translate(input: &[u8], dimensions: &[i32]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    ensure!(read_varint(&mut c)? == 0x32, "Expected 777 play login");
    let mut out = packet(0x30);
    ensure!(c.remaining() >= 4, "Missing entity ID");
    out.put_i32(c.get_i32());
    boolean(&mut c, &mut out)?;
    let worlds = read_varint(&mut c)?;
    ensure!((0..=1024).contains(&worlds), "Invalid world count");
    write_varint(&mut out, worlds);
    for _ in 0..worlds {
        string(&mut c, &mut out)?;
    }
    for _ in 0..3 {
        integer(&mut c, &mut out)?;
    }
    for _ in 0..3 {
        boolean(&mut c, &mut out)?;
    }
    write_varint(&mut out, map_id(dimensions, read_varint(&mut c)?)?);
    string(&mut c, &mut out)?;
    ensure!(c.remaining() >= 8, "Missing seed");
    out.put_i64(c.get_i64());
    let mode = read_varint(&mut c)?;
    ensure!((0..=3).contains(&mode), "Unknown game mode");
    out.put_u8(mode as u8);
    let previous = read_varint(&mut c)?;
    ensure!((0..=4).contains(&previous), "Unknown previous mode");
    out.put_u8(if previous == 0 {
        255
    } else {
        (previous - 1) as u8
    });
    boolean(&mut c, &mut out)?;
    boolean(&mut c, &mut out)?;
    ensure!(c.has_remaining(), "Missing death flag");
    let death = c.get_u8();
    ensure!(death <= 1, "Invalid death flag");
    out.put_u8(death);
    if death == 1 {
        string(&mut c, &mut out)?;
        ensure!(c.remaining() >= 8, "Missing death position");
        out.put_u64(c.get_u64());
    }
    integer(&mut c, &mut out)?;
    integer(&mut c, &mut out)?;

    ensure!(c.has_remaining(), "Missing onlineMode");
    ensure!(c.get_u8() <= 1, "Invalid onlineMode");
    boolean(&mut c, &mut out)?;
    ensure!(!c.has_remaining(), "Trailing login bytes");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(mode: i32, previous: i32, death: bool) -> BytesMut {
        let mut b = packet(0x32);
        b.put_i32(123);
        b.put_u8(0);
        write_varint(&mut b, 1);
        write_string(&mut b, "minecraft:overworld");
        for n in [100, 8, 8] {
            write_varint(&mut b, n)
        }
        b.extend_from_slice(&[0, 1, 0]);
        write_varint(&mut b, 0);
        write_string(&mut b, "minecraft:overworld");
        b.put_i64(-1);
        write_varint(&mut b, mode);
        write_varint(&mut b, previous);
        b.extend_from_slice(&[0, 0, u8::from(death)]);
        if death {
            write_string(&mut b, "minecraft:the_nether");
            b.put_u64(123)
        }
        write_varint(&mut b, 0);
        write_varint(&mut b, 63);
        b.extend_from_slice(&[0, 0]);
        b
    }
    #[test]
    fn modes_and_death() {
        for mode in 0..4 {
            for previous in 0..5 {
                for death in [false, true] {
                    let input = fixture(mode, previous, death);
                    let output = translate(&input, &[2]).unwrap();
                    assert_eq!(output[0], 0x30);
                    assert_eq!(output.len(), input.len() - 1);
                    let needle = [255u8; 8];
                    let seed = output.windows(8).position(|s| s == needle).unwrap();
                    assert_eq!(output[seed + 8], mode as u8);
                    assert_eq!(
                        output[seed + 9],
                        if previous == 0 {
                            255
                        } else {
                            previous as u8 - 1
                        }
                    );
                }
            }
        }
    }
    #[test]
    fn missing_dimension() {
        assert!(translate(&fixture(0, 0, false), &[]).is_err());
    }
    #[test]
    fn truncated() {
        let b = fixture(0, 0, true);
        for length in 0..b.len() {
            assert!(translate(&b[..length], &[0]).is_err());
        }
    }
}
