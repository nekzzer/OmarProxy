
use super::{
    data::{self, Data},
    io::R,
    item, text,
};
use crate::protocol::{nbt, write_varint};
use anyhow::{bail, Result};
use bytes::{BufMut, BytesMut};

fn remap(class: u8, idx: u8) -> Option<(u8, i32)> {
    Some(match idx {
        0 => (0, 0),
        1 => (1, 1),
        2 => (2, 5),
        3 => (3, 7),
        4 => (4, 7),
        5 => (5, 7),
        6 => (6, 18),
        _ if class & data::LIVING != 0 => match idx {
            7 => (8, 0),
            8 => (9, 2),
            10 => (11, 7),
            11 => (12, 1),
            12 => (13, 1),
            13 => (14, 10),
            _ if class & data::PLAYER != 0 => match idx {
                14 => (17, 2),
                15 => (18, 1),
                16 => (16, 0),
                17 => (15, 0),
                _ => return None,
            },
            _ if class & data::ARMOR_STAND != 0 => match idx {
                14 => (15, 0),
                15..=20 => (idx + 1, 8),
                _ => return None,
            },
            14 if class & data::MOB != 0 => (15, 0),
            _ => return None,
        },
        7 if class & data::ITEM != 0 => (8, 6),
        7 if class & data::ITEM_FRAME != 0 => (9, 6),
        8 if class & data::ITEM_FRAME != 0 => (10, 1),
        7 if class & data::FALLING_BLOCK != 0 => (8, 9),
        _ => return None,
    })
}

fn skip_particle(r: &mut R) -> Result<()> {
    match r.varint()? {
        3 | 23 => {
            r.varint()?;
        }
        14 => {
            r.take(16)?;
        }
        34 => {
            item::read(r)?;
        }
        _ => {}
    }
    Ok(())
}

pub fn convert(r: &mut R, class: u8, d: &Data) -> Result<BytesMut> {
    let mut out = BytesMut::new();
    loop {
        let idx = r.u8()?;
        if idx == 0xff {
            break;
        }
        let kind = r.varint()?;
        let target = remap(class, idx).filter(|(_, expected)| *expected == kind);
        let mut v = BytesMut::new();
        let new_kind = match kind {
            0 => {
                v.put_u8(r.u8()?);
                0
            }
            1 => {
                write_varint(&mut v, r.varint()?);
                1
            }
            2 => {
                v.put_f32(r.f32()?);
                3
            }
            3 => {
                crate::protocol::write_string(&mut v, &r.string(32767)?);
                4
            }
            4 => {
                nbt::write(&mut v, &text::json(&r.string(262144)?));
                5
            }
            5 => {
                if r.bool()? {
                    v.put_u8(1);
                    nbt::write(&mut v, &text::json(&r.string(262144)?));
                } else {
                    v.put_u8(0);
                }
                6
            }
            6 => {
                let (slot, _) = item::read(r)?;
                item::write(&mut v, slot.as_ref(), d);
                7
            }
            7 => {
                v.put_u8(r.u8()?);
                8
            }
            8 => {
                v.extend_from_slice(r.take(12)?);
                9
            }
            9 => {
                v.put_i64(r.i64()?);
                10
            }
            10 => {
                let present = r.bool()?;
                v.put_u8(u8::from(present));
                if present {
                    v.put_i64(r.i64()?);
                }
                11
            }
            11 => {
                write_varint(&mut v, r.varint()?);
                12
            }
            12 => {
                let present = r.bool()?;
                v.put_u8(u8::from(present));
                if present {
                    v.extend_from_slice(&r.uuid()?);
                }
                13
            }
            13 => {
                let s = r.varint()?;
                write_varint(&mut v, if s == 0 { 0 } else { d.state(s) });
                15
            }
            14 => {
                r.legacy_nbt()?;
                -1
            }
            15 => {
                skip_particle(r)?;
                -1
            }
            16 => {
                for _ in 0..3 {
                    write_varint(&mut v, r.varint()?);
                }
                18
            }
            17 => {
                write_varint(&mut v, r.varint()?);
                19
            }
            18 => {
                let pose = r.varint()?;
                write_varint(&mut v, if pose == 6 { 7 } else { pose });
                20
            }
            _ => bail!("Unknown metadata type {kind}"),
        };
        let Some((new_idx, _)) = target else { continue };
        if new_kind < 0 {
            continue;
        }
        out.put_u8(new_idx);
        if class & data::PLAYER != 0 && new_idx == 15 {
            write_varint(&mut out, 38);
            write_varint(&mut out, i32::from(v[0] != 0));
            continue;
        }
        write_varint(&mut out, new_kind);
        out.extend_from_slice(&v);
    }
    Ok(out)
}
