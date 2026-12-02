use crate::protocol::{nbt, *};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
fn skip(r: &mut Cursor<&[u8]>, n: usize) -> Result<()> {
    ensure!(r.remaining() >= n, "truncated tab");
    r.advance(n);
    Ok(())
}
fn blob(r: &mut Cursor<&[u8]>) -> Result<()> {
    let n = read_varint(r)?;
    ensure!((0..=65536).contains(&n), "tab blob");
    skip(r, n as usize)
}
pub fn highlight(p: &[u8]) -> Result<BytesMut> {
    let mut r = Cursor::new(p);
    ensure!(read_varint(&mut r)? == 0x44, "not player info");
    ensure!(r.has_remaining(), "flags");
    let flags = r.get_u8();

    if flags & (1 | 32) == 0 {
        return Ok(BytesMut::from(p));
    }
    let n = read_varint(&mut r)?;
    ensure!((0..=100000).contains(&n), "tab count");
    let bots: std::collections::HashMap<_, _> = super::lock()
        .bots
        .iter()
        .filter(|b| !b.task.is_finished())
        .map(|b| (super::client::offline_uuid(&b.name), b.name.clone()))
        .collect();
    let mut out = packet(0x44);
    out.put_u8(flags | 32);
    write_varint(&mut out, n);
    for _ in 0..n {
        ensure!(r.remaining() >= 16, "uuid");
        let mut uuid = [0; 16];
        r.copy_to_slice(&mut uuid);
        out.extend_from_slice(&uuid);
        let mut name = bots.get(&uuid).cloned();
        for action in 0..8 {
            let start = r.position() as usize;
            if flags & (1 << action) != 0 {
                match action {
                    0 => {
                        let profile = read_string(&mut r, 16)?;
                        if bots.values().any(|v| v == &profile) {
                            name = Some(profile);
                        }
                        let count = read_varint(&mut r)?;
                        ensure!((0..=1024).contains(&count), "properties");
                        for _ in 0..count {
                            read_string(&mut r, 32767)?;
                            read_string(&mut r, 32767)?;
                            ensure!(r.has_remaining(), "signature");
                            if r.get_u8() != 0 {
                                read_string(&mut r, 32767)?;
                            }
                        }
                    }
                    1 => {
                        ensure!(r.has_remaining(), "chat");
                        if r.get_u8() != 0 {
                            skip(&mut r, 24)?;
                            blob(&mut r)?;
                            blob(&mut r)?;
                        }
                    }
                    2 | 4 | 6 => {
                        read_varint(&mut r)?;
                    }
                    3 | 7 => skip(&mut r, 1)?,
                    5 => {
                        ensure!(r.has_remaining(), "display");
                        if r.get_u8() != 0 {
                            nbt::read(&mut r)?;
                        }
                    }
                    _ => unreachable!(),
                }
            }
            if action == 5 {
                if let Some(name) = &name {
                    out.put_u8(1);
                    use crate::ui::theme;
                    nbt::write(
                        &mut out,
                        &theme::join(vec![
                            theme::text("бот  ", theme::QUIET),
                            theme::text(name, theme::TEXT),
                        ]),
                    );
                } else if flags & 32 != 0 {
                    out.extend_from_slice(&p[start..r.position() as usize]);
                } else {
                    out.put_u8(0);
                }
            } else {
                out.extend_from_slice(&p[start..r.position() as usize]);
            }
        }
    }
    ensure!(!r.has_remaining(), "trailing tab bytes");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn latency_preserves_display_and_truncation_fails() {
        let mut p = packet(0x44);
        p.put_u8(16);
        write_varint(&mut p, 1);
        p.extend_from_slice(&[0; 16]);
        write_varint(&mut p, 42);
        assert_eq!(highlight(&p).unwrap(), p);
        let mut malformed = packet(0x44);
        malformed.put_u8(1);
        write_varint(&mut malformed, 1);
        assert!(highlight(&malformed).is_err());
    }
}
