use anyhow::{bail, ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    Bytes(Vec<u8>),
    String(Vec<u8>),
    List(u8, Vec<Tag>),
    Compound(Vec<(Vec<u8>, Tag)>),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
}
impl Tag {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Byte(_) => 1,
            Self::Short(_) => 2,
            Self::Int(_) => 3,
            Self::Long(_) => 4,
            Self::Float(_) => 5,
            Self::Double(_) => 6,
            Self::Bytes(_) => 7,
            Self::String(_) => 8,
            Self::List(..) => 9,
            Self::Compound(_) => 10,
            Self::Ints(_) => 11,
            Self::Longs(_) => 12,
        }
    }
}
fn take(c: &mut Cursor<&[u8]>, n: usize) -> Result<Vec<u8>> {
    ensure!(n <= c.remaining(), "Truncated NBT");
    let mut b = vec![0; n];
    c.copy_to_slice(&mut b);
    Ok(b)
}
fn string(c: &mut Cursor<&[u8]>) -> Result<Vec<u8>> {
    ensure!(c.remaining() >= 2, "Truncated NBT string");
    let n = c.get_u16() as usize;
    take(c, n)
}
fn count(c: &mut Cursor<&[u8]>) -> Result<usize> {
    ensure!(c.remaining() >= 4, "Truncated NBT count");
    let n = c.get_i32();
    ensure!((0..=2097151).contains(&n), "Invalid NBT count");
    Ok(n as usize)
}
pub fn read(c: &mut Cursor<&[u8]>) -> Result<Option<Tag>> {
    ensure!(c.has_remaining(), "Missing NBT");
    let k = c.get_u8();
    if k == 0 {
        return Ok(None);
    }
    let mut budget = 2097152;
    Ok(Some(payload(c, k, 0, &mut budget)?))
}
fn payload(c: &mut Cursor<&[u8]>, k: u8, depth: usize, budget: &mut usize) -> Result<Tag> {
    ensure!(depth < 64 && *budget > 0, "NBT complexity limit");
    *budget -= 1;
    let size = match k {
        1 => 1,
        2 => 2,
        3 | 5 => 4,
        4 | 6 => 8,
        _ => 0,
    };
    ensure!(c.remaining() >= size, "Truncated NBT number");
    Ok(match k {
        1 => Tag::Byte(c.get_i8()),
        2 => Tag::Short(c.get_i16()),
        3 => Tag::Int(c.get_i32()),
        4 => Tag::Long(c.get_i64()),
        5 => Tag::Float(c.get_u32()),
        6 => Tag::Double(c.get_u64()),
        7 => {
            let n = count(c)?;
            Tag::Bytes(take(c, n)?)
        }
        8 => Tag::String(string(c)?),
        9 => {
            ensure!(c.has_remaining(), "Missing list type");
            let kind = c.get_u8();
            let n = count(c)?;
            ensure!(n <= *budget, "NBT list budget");
            ensure!(kind <= 12 && (kind != 0 || n == 0), "Invalid list type");
            let mut v = Vec::new();
            for _ in 0..n {
                v.push(payload(c, kind, depth + 1, budget)?)
            }
            Tag::List(kind, v)
        }
        10 => {
            let mut v = Vec::new();
            loop {
                ensure!(c.has_remaining(), "Unterminated compound");
                let kind = c.get_u8();
                if kind == 0 {
                    break;
                }
                let name = string(c)?;
                v.push((name, payload(c, kind, depth + 1, budget)?));
            }
            Tag::Compound(v)
        }
        11 => {
            let n = count(c)?;
            ensure!(n <= c.remaining() / 4, "Truncated int array");
            Tag::Ints((0..n).map(|_| c.get_i32()).collect())
        }
        12 => {
            let n = count(c)?;
            ensure!(n <= c.remaining() / 8, "Truncated long array");
            Tag::Longs((0..n).map(|_| c.get_i64()).collect())
        }
        _ => bail!("Unknown NBT type {k}"),
    })
}
pub fn write(out: &mut BytesMut, tag: &Tag) {
    out.put_u8(tag.kind());
    write_payload(out, tag)
}
fn put_string(b: &mut BytesMut, s: &[u8]) {
    b.put_u16(s.len().try_into().expect("NBT string length"));
    b.extend_from_slice(s)
}
fn write_payload(b: &mut BytesMut, t: &Tag) {
    match t {
        Tag::Byte(v) => b.put_i8(*v),
        Tag::Short(v) => b.put_i16(*v),
        Tag::Int(v) => b.put_i32(*v),
        Tag::Long(v) => b.put_i64(*v),
        Tag::Float(v) => b.put_u32(*v),
        Tag::Double(v) => b.put_u64(*v),
        Tag::Bytes(v) => {
            b.put_i32(v.len() as i32);
            b.extend_from_slice(v)
        }
        Tag::String(v) => put_string(b, v),
        Tag::List(k, v) => {
            b.put_u8(*k);
            b.put_i32(v.len() as i32);
            for x in v {
                write_payload(b, x)
            }
        }
        Tag::Compound(v) => {
            for (n, x) in v {
                b.put_u8(x.kind());
                put_string(b, n);
                write_payload(b, x)
            }
            b.put_u8(0)
        }
        Tag::Ints(v) => {
            b.put_i32(v.len() as i32);
            for x in v {
                b.put_i32(*x)
            }
        }
        Tag::Longs(v) => {
            b.put_i32(v.len() as i32);
            for x in v {
                b.put_i64(*x)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let t = Tag::Compound(vec![
            (b"height".to_vec(), Tag::Longs(vec![1, -2])),
            (b"text".to_vec(), Tag::String(vec![0xc0, 0x80])),
        ]);
        let mut b = BytesMut::new();
        write(&mut b, &t);
        assert_eq!(read(&mut Cursor::new(b.as_ref())).unwrap(), Some(t));
    }
    #[test]
    fn rejects_truncation() {
        for data in [
            &[10, 8, 0, 5][..],
            &[12, 127, 255, 255, 255],
            &[9, 0, 0, 0, 0, 1],
        ] {
            assert!(read(&mut Cursor::new(data)).is_err())
        }
    }
}
