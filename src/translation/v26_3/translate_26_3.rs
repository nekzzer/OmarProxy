use crate::protocol::*;
use anyhow::{ensure, Result};
use bytes::BytesMut;
use std::io::Cursor;
#[derive(Clone, Copy)]
pub enum Direction {
    ToClient,
    ToServer,
}
pub fn keepalive(input: &[u8], direction: Direction) -> Result<BytesMut> {
    let (source, target) = match direction {
        Direction::ToClient => (0x2d, 0x2b),
        Direction::ToServer => (0x1b, 0x1c),
    };
    let mut c = Cursor::new(input);
    ensure!(read_varint(&mut c)? == source, "Not a keepalive packet");
    let offset = c.position() as usize;
    ensure!(
        input.len() - offset == 8,
        "Keepalive requires signed 64-bit payload"
    );
    let mut out = packet(target);
    out.extend_from_slice(&input[offset..]);
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_ids() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../assets/protocol-26.3-mojang.json"))
                .unwrap();
        assert_eq!(data["version"]["protocol_version"], 777);
        assert_eq!(data["states"]["play"]["CLIENTBOUND"]["KEEP_ALIVE"], 0x2d);
        assert_eq!(data["states"]["play"]["SERVERBOUND"]["KEEP_ALIVE"], 0x1c);
    }
    #[test]
    fn exact_payload() {
        for (direction, source, target) in [
            (Direction::ToClient, 0x2d, 0x2b),
            (Direction::ToServer, 0x1b, 0x1c),
        ] {
            for value in [i64::MIN, -1, 0, 42, i64::MAX] {
                let mut p = packet(source);
                p.extend_from_slice(&value.to_be_bytes());
                let out = keepalive(&p, direction).unwrap();
                assert_eq!(out[0], target);
                assert_eq!(&out[1..], &value.to_be_bytes());
            }
        }
    }
    #[test]
    fn rejects_unverified_packets() {
        assert!(keepalive(&[0x32; 9], Direction::ToClient).is_err());
        assert!(keepalive(&[0x2d; 8], Direction::ToClient).is_err());
    }
}
