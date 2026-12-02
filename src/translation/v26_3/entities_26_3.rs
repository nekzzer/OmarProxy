use crate::{protocol::*, translate_1_21_4::map_id};
use anyhow::{ensure, Result};
use bytes::{Buf, BytesMut};
use std::{io::Cursor, sync::OnceLock};
fn types() -> &'static (Vec<i32>, Vec<String>) {
    static DATA: OnceLock<(Vec<i32>, Vec<String>)> = OnceLock::new();
    DATA.get_or_init(|| {
        let v: serde_json::Value =
            serde_json::from_str(include_str!("../../../assets/entities-26.3.json")).unwrap();
        (
            v["to_client"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap() as i32)
                .collect(),
            v["names"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_owned())
                .collect(),
        )
    })
}
fn copy(c: &mut Cursor<&[u8]>, out: &mut BytesMut, n: usize) -> Result<()> {
    ensure!(c.remaining() >= n, "Truncated entity spawn");
    let start = c.position() as usize;
    out.extend_from_slice(&c.get_ref()[start..start + n]);
    c.advance(n);
    Ok(())
}
pub fn spawn(input: &[u8]) -> Result<BytesMut> {
    let mut c = Cursor::new(input);
    ensure!(read_varint(&mut c)? == 1, "Expected spawn entity");
    let mut out = packet(1);
    write_varint(&mut out, read_varint(&mut c)?);
    copy(&mut c, &mut out, 16)?;
    let old = read_varint(&mut c)?;
    write_varint(&mut out, map_id(&types().0, old)?);
    copy(&mut c, &mut out, 24)?;
    ensure!(c.has_remaining(), "Missing velocity");
    let marker = c.get_ref()[c.position() as usize];
    copy(&mut c, &mut out, if marker == 0 { 1 } else { 6 })?;
    if marker != 0 && marker & 4 != 0 {
        write_varint(&mut out, read_varint(&mut c)?);
    }
    copy(&mut c, &mut out, 3)?;
    let data = read_varint(&mut c)?;
    let data = if types().1[old as usize] == "minecraft:falling_block" {
        map_id(&crate::static_26_3::mappings().blocks.to_client, data)?
    } else {
        data
    };
    write_varint(&mut out, data);
    ensure!(!c.has_remaining(), "Trailing spawn bytes");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(name: &str, data: i32) -> BytesMut {
        let id = types().1.iter().position(|n| n == name).unwrap();
        let mut b = packet(1);
        write_varint(&mut b, 42);
        b.extend_from_slice(&[0; 16]);
        write_varint(&mut b, id as i32);
        b.extend_from_slice(&[0; 28]);
        write_varint(&mut b, data);
        b
    }
    #[test]
    fn pig_spawn() {
        let b = fixture("minecraft:pig", 0);
        assert!(spawn(&b).is_ok());
    }
    #[test]
    fn falling_block() {
        let b = fixture("minecraft:falling_block", 0);
        assert!(spawn(&b).is_ok());
        let b = fixture("minecraft:falling_block", i32::MAX);
        assert!(spawn(&b).is_err());
    }
    #[test]
    fn unknown_type_rejected() {
        let index = types().0.iter().position(|i| *i < 0).unwrap();
        let b = fixture(&types().1[index], 0);
        assert!(spawn(&b).is_err());
    }
    #[test]
    fn truncations() {
        let b = fixture("minecraft:pig", 0);
        for i in 0..b.len() {
            assert!(spawn(&b[..i]).is_err());
        }
    }
}
