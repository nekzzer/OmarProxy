use crate::protocol::*;
use anyhow::{ensure, Result};
use bytes::BytesMut;
use std::io::Cursor;

pub fn serverbound(input: &[u8]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    let source = read_varint(&mut c)?;
    let start = c.position() as usize;
    let (target, length) = match source {
        0x1d => (0x1e, 25),
        0x1e => (0x1f, 33),
        0x1f => (0x20, 9),
        0x20 => (0x21, 1),
        0 => {
            read_varint(&mut c)?;
            ensure!(
                c.position() as usize == input.len(),
                "Trailing teleport confirmation"
            );
            return Ok(BytesMut::from(input));
        }
        _ => anyhow::bail!("Unsupported movement packet {source:#x}"),
    };
    ensure!(input.len() - start == length, "Invalid movement length");
    let mut out = packet(target);
    out.extend_from_slice(&input[start..]);
    Ok(out)
}

pub fn teleport(input: &[u8]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    ensure!(read_varint(&mut c)? == 0x49, "Expected teleport");
    let start = c.position() as usize;
    read_varint(&mut c)?;
    ensure!(
        input.len() - c.position() as usize == 60,
        "Invalid position/motion/flags length"
    );
    let mut out = packet(0x46);
    out.extend_from_slice(&input[start..]);
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_preserved() {
        for (old, new, size) in [
            (0x1d, 0x1e, 25),
            (0x1e, 0x1f, 33),
            (0x1f, 0x20, 9),
            (0x20, 0x21, 1),
        ] {
            let mut p = packet(old);
            p.extend_from_slice(&vec![0; size]);
            *p.last_mut().unwrap() = 3;
            let out = serverbound(&p).unwrap();
            assert_eq!(out[0], new);
            assert_eq!(&out[1..], &p[1..]);
        }
    }
    #[test]
    fn confirm_multibyte() {
        let mut p = packet(0);
        write_varint(&mut p, 1000);
        assert_eq!(serverbound(&p).unwrap(), p);
        p.extend_from_slice(&[0]);
        assert!(serverbound(&p).is_err());
    }
    #[test]
    fn teleport_preserved() {
        let mut p = packet(0x49);
        write_varint(&mut p, 1200);
        p.extend_from_slice(&[0; 60]);
        let out = teleport(&p).unwrap();
        assert_eq!(out[0], 0x46);
        assert_eq!(&out[1..], &p[1..]);
    }
    #[test]
    fn truncated_rejected() {
        assert!(serverbound(&[0x1d, 0]).is_err());
        assert!(teleport(&[0x49, 0]).is_err());
    }
}
