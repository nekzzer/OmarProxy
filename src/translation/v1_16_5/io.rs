
use crate::protocol::{nbt, write_varint};
use anyhow::{ensure, Result};
use bytes::{BufMut, BytesMut};
use std::io::Cursor;

pub struct R<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, p: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.b.len() - self.p
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.remaining(), "Truncated packet");
        let s = &self.b[self.p..self.p + n];
        self.p += n;
        Ok(s)
    }
    pub fn rest_preview(&self) -> &'a [u8] {
        &self.b[self.p..]
    }
    pub fn rest(&mut self) -> &'a [u8] {
        let s = &self.b[self.p..];
        self.p = self.b.len();
        s
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn i8(&mut self) -> Result<i8> {
        Ok(self.u8()? as i8)
    }
    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }
    pub fn i16(&mut self) -> Result<i16> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into()?))
    }
    pub fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into()?))
    }
    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into()?))
    }
    pub fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_be_bytes(self.take(4)?.try_into()?))
    }
    pub fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into()?))
    }
    pub fn uuid(&mut self) -> Result<[u8; 16]> {
        Ok(self.take(16)?.try_into()?)
    }
    pub fn varint(&mut self) -> Result<i32> {
        let mut c = Cursor::new(&self.b[self.p..]);
        let v = crate::protocol::read_varint(&mut c)?;
        self.p += c.position() as usize;
        Ok(v)
    }
    pub fn varlong(&mut self) -> Result<i64> {
        let mut result = 0i64;
        for i in 0..10 {
            let b = self.u8()?;
            result |= i64::from(b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(result);
            }
        }
        anyhow::bail!("VarLong too long")
    }
    pub fn len(&mut self, max: usize) -> Result<usize> {
        let n = self.varint()?;
        ensure!(n >= 0 && n as usize <= max, "Invalid length {n}");
        Ok(n as usize)
    }
    pub fn string(&mut self, max: usize) -> Result<String> {
        let n = self.len(max * 4)?;
        Ok(String::from_utf8(self.take(n)?.to_vec())?)
    }
    pub fn legacy_nbt(&mut self) -> Result<Option<nbt::Tag>> {
        let kind = self.u8()?;
        if kind == 0 {
            return Ok(None);
        }
        let name = u16::from_be_bytes(self.take(2)?.try_into()?) as usize;
        self.take(name)?;
        let mut buf = Vec::with_capacity(1 + self.remaining());
        buf.push(kind);
        buf.extend_from_slice(&self.b[self.p..]);
        let mut c = Cursor::new(buf.as_slice());
        let tag = nbt::read(&mut c)?;
        self.p += c.position() as usize - 1;
        Ok(tag)
    }
}

pub fn varlong(b: &mut BytesMut, v: i64) {
    let mut v = v as u64;
    loop {
        if v & !0x7f == 0 {
            b.put_u8(v as u8);
            return;
        }
        b.put_u8((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
}

pub fn bool(b: &mut BytesMut, v: bool) {
    b.put_u8(u8::from(v));
}

pub fn len(b: &mut BytesMut, n: usize) {
    write_varint(b, n as i32);
}

pub fn legacy_nbt(b: &mut BytesMut, tag: Option<&nbt::Tag>) {
    match tag {
        None => b.put_u8(0),
        Some(t) => {
            let mut tmp = BytesMut::new();
            nbt::write(&mut tmp, t);
            b.put_u8(tmp[0]);
            b.put_u16(0);
            b.extend_from_slice(&tmp[1..]);
        }
    }
}

pub fn bitset(b: &mut BytesMut, mask: u64) {
    if mask == 0 {
        write_varint(b, 0);
    } else {
        write_varint(b, 1);
        b.put_u64(mask);
    }
}

pub fn lp_vec3(b: &mut BytesMut, v: [f64; 3]) {
    const MAX: f64 = 32766.0;
    let clean = |x: f64| {
        if x.is_nan() {
            0.0
        } else {
            x.clamp(-1.7179869183e10, 1.7179869183e10)
        }
    };
    let [x, y, z] = v.map(clean);
    let max = x.abs().max(y.abs()).max(z.abs());
    if max < 3.051944088384301e-5 {
        b.put_u8(0);
        return;
    }
    let scale = max.ceil() as u64;
    let continuation = scale > 3;
    let markers = if continuation { (scale & 3) | 4 } else { scale };
    let pack = |v: f64| ((v / scale as f64 * 0.5 + 0.5) * MAX).round() as u64 & 0x7fff;
    let packed = markers | pack(x) << 3 | pack(y) << 18 | pack(z) << 33;
    b.put_u8(packed as u8);
    b.put_u8((packed >> 8) as u8);
    b.put_u32((packed >> 16) as u32);
    if continuation {
        write_varint(b, (scale >> 2) as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lp_vec3_roundtrip() {
        for v in [[0.0, 0.0, 0.0], [0.5, -0.25, 0.1], [5.0, -7.5, 0.0]] {
            let mut b = BytesMut::new();
            lp_vec3(&mut b, v);
            let mut c = Cursor::new(&b[..]);
            let b0 = c.get_ref()[0];
            if b0 == 0 {
                assert_eq!(v, [0.0; 3]);
                continue;
            }
            let raw = &b[..];
            let packed = u64::from(raw[0])
                | u64::from(raw[1]) << 8
                | u64::from(u32::from_be_bytes(raw[2..6].try_into().unwrap())) << 16;
            let mut scale = u64::from(b0 & 3);
            if b0 & 4 != 0 {
                c.set_position(6);
                scale |= (crate::protocol::read_varint(&mut c).unwrap() as u64) << 2;
            }
            let un = |p: u64| ((p & 0x7fff) as f64).min(32766.0) * 2.0 / 32766.0 - 1.0;
            let got = [un(packed >> 3), un(packed >> 18), un(packed >> 33)].map(|x| x * scale as f64);
            for i in 0..3 {
                assert!((got[i] - v[i]).abs() < 0.01, "{got:?} {v:?}");
            }
        }
    }
    #[test]
    fn legacy_nbt_roundtrip() {
        let t = nbt::Tag::Compound(vec![(b"a".to_vec(), nbt::Tag::Int(5))]);
        let mut b = BytesMut::new();
        legacy_nbt(&mut b, Some(&t));
        b.put_u8(42);
        let mut r = R::new(&b);
        assert_eq!(r.legacy_nbt().unwrap(), Some(t));
        assert_eq!(r.u8().unwrap(), 42);
    }
}
