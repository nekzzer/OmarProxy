use anyhow::{bail, ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::{Cursor, Read, Write};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAX: usize = 2_097_151;
pub fn read_varint(c: &mut Cursor<&[u8]>) -> Result<i32> {
    let mut n = 0u32;
    for shift in (0..35).step_by(7) {
        ensure!(c.has_remaining(), "Truncated VarInt");
        let b = c.get_u8();
        ensure!(shift != 28 || b < 16, "VarInt overflow");
        n |= u32::from(b & 127) << shift;
        if b & 128 == 0 {
            return Ok(n as i32);
        }
    }
    bail!("VarInt overflow")
}
pub fn write_varint(b: &mut BytesMut, n: i32) {
    let mut n = n as u32;
    while n > 127 {
        b.put_u8((n as u8 & 127) | 128);
        n >>= 7;
    }
    b.put_u8(n as u8);
}
pub fn read_string(c: &mut Cursor<&[u8]>, max: usize) -> Result<String> {
    let n = read_varint(c)?;
    ensure!(
        n >= 0 && n as usize <= max && c.remaining() >= n as usize,
        "Invalid string length"
    );
    let start = c.position() as usize;
    let s = std::str::from_utf8(&c.get_ref()[start..start + n as usize])?.to_owned();
    c.set_position((start + n as usize) as u64);
    Ok(s)
}
pub fn write_string(b: &mut BytesMut, s: &str) {
    write_varint(b, s.len() as i32);
    b.extend_from_slice(s.as_bytes());
}
pub fn text(b: &mut BytesMut, s: &str) {
    if s.contains('\0') || s.chars().any(|c| c.len_utf8() == 4) {
        use ghast::protocol::nbt::{AnonNbt, Tag};
        let tag = AnonNbt::from_tag(&Tag::String(s.to_owned())).expect("NBT string too long");
        b.extend_from_slice(tag.as_bytes());
        return;
    }
    b.put_u8(8);
    b.put_u16(s.len().try_into().expect("NBT string too long"));
    b.extend_from_slice(s.as_bytes());
}
pub fn packet(id: i32) -> BytesMut {
    let mut b = BytesMut::new();
    write_varint(&mut b, id);
    b
}
pub fn id(b: &[u8]) -> Result<i32> {
    read_varint(&mut Cursor::new(b))
}
pub async fn read_packet<R: AsyncRead + Unpin>(r: &mut R, compression: i32) -> Result<BytesMut> {
    let mut prefix = Vec::new();
    loop {
        let b = r.read_u8().await?;
        prefix.push(b);
        ensure!(prefix.len() <= 3, "Frame too long");
        if b & 128 == 0 {
            break;
        }
    }
    let n = read_varint(&mut Cursor::new(prefix.as_slice()))? as usize;
    ensure!(n > 0 && n <= MAX, "Invalid frame length");
    let mut frame = vec![0; n];
    r.read_exact(&mut frame).await?;
    if compression < 0 {
        return Ok(BytesMut::from(frame.as_slice()));
    }
    let mut c = Cursor::new(frame.as_slice());
    let size = read_varint(&mut c)?;
    ensure!(size >= 0 && size as usize <= MAX, "Invalid inflated size");
    let data = &frame[c.position() as usize..];
    if size == 0 {
        ensure!(!data.is_empty(), "Empty packet");
        return Ok(BytesMut::from(data));
    }
    ensure!(size >= compression, "Compressed packet below threshold");
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .take(MAX as u64 + 1)
        .read_to_end(&mut out)?;
    ensure!(out.len() == size as usize, "Inflated size mismatch");
    Ok(BytesMut::from(out.as_slice()))
}
pub async fn send<W: AsyncWrite + Unpin>(w: &mut W, data: &[u8], compression: i32) -> Result<()> {
    ensure!(!data.is_empty() && data.len() <= MAX, "Invalid packet size");
    let mut body = BytesMut::new();
    if compression >= 0 {
        if data.len() >= compression as usize {
            write_varint(&mut body, data.len() as i32);
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            z.write_all(data)?;
            body.extend_from_slice(&z.finish()?);
        } else {
            write_varint(&mut body, 0);
            body.extend_from_slice(data);
        }
    } else {
        body.extend_from_slice(data);
    }
    ensure!(body.len() <= MAX, "Frame too large");
    let mut prefix = BytesMut::new();
    write_varint(&mut prefix, body.len() as i32);
    w.write_all(&prefix).await?;
    w.write_all(&body).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn varints() {
        for n in [0, 127, 128, 774, i32::MAX, -1, i32::MIN] {
            let mut b = BytesMut::new();
            write_varint(&mut b, n);
            assert_eq!(read_varint(&mut Cursor::new(b.as_ref())).unwrap(), n);
        }
    }
    #[test]
    fn nbt_string() {
        let mut b = BytesMut::new();
        text(&mut b, "Hi");
        assert_eq!(&b[..], &[8, 0, 2, 72, 105]);
    }
    #[tokio::test]
    async fn framing() {
        for threshold in [-1, 0, 256] {
            for size in [20, 1024] {
                let data = vec![42; size];
                let (mut a, mut b) = tokio::io::duplex(4096);
                send(&mut a, &data, threshold).await.unwrap();
                assert_eq!(&read_packet(&mut b, threshold).await.unwrap()[..], data);
            }
        }
    }
}
