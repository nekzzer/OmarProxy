use crate::protocol::*;
use bytes::{BufMut, BytesMut};

pub fn login() -> BytesMut {
    let mut b = packet(0x30);
    b.put_i32(1);
    b.put_u8(0);
    write_varint(&mut b, 1);
    write_string(&mut b, "minecraft:overworld");
    for n in [100, 2, 2] {
        write_varint(&mut b, n);
    }
    b.extend_from_slice(&[0, 1, 0]);
    write_varint(&mut b, 0);
    write_string(&mut b, "minecraft:overworld");
    b.put_i64(0);
    b.extend_from_slice(&[2, 255, 0, 1, 0]);
    write_varint(&mut b, 0);
    write_varint(&mut b, 64);
    b.put_u8(0);
    b
}
pub fn position(teleport: i32) -> BytesMut {
    position_at(teleport, [8.5, 65.0, 8.5])
}
pub fn position_at(teleport: i32, at: [f64; 3]) -> BytesMut {
    let mut b = packet(0x46);
    write_varint(&mut b, teleport);
    for n in [at[0], at[1], at[2], 0.0, 0.0, 0.0] {
        b.put_f64(n);
    }
    b.put_f32(0.0);
    b.put_f32(0.0);
    b.put_u32(0);
    b
}
pub fn commands() -> BytesMut {
    command_packet(&[
        ("omar", false),
        ("online", false),
        ("ping", false),
        ("spawn", false),
        ("connect", true),
        ("version", true),
        ("bots", true),
        ("settings", true),
        ("login", true),
        ("l", true),
        ("register", true),
        ("reg", true),
        ("plan", true),
        ("plans", false),
        ("help", true),
    ])
}
pub fn auth_commands() -> BytesMut {
    command_packet(&[
        ("login", true),
        ("l", true),
        ("register", true),
        ("reg", true),
        ("help", true),
    ])
}
fn command_packet(commands: &[(&str, bool)]) -> BytesMut {
    let mut b = packet(0x10);
    write_varint(
        &mut b,
        (1 + commands
            .iter()
            .map(|(_, args)| if *args { 2 } else { 1 })
            .sum::<usize>()) as i32,
    );
    b.put_u8(0);
    write_varint(&mut b, commands.len() as i32);
    let mut index = 1;
    for (_, args) in commands {
        write_varint(&mut b, index);
        index += if *args { 2 } else { 1 };
    }
    index = 1;
    for (name, args) in commands {
        b.put_u8(5);
        write_varint(&mut b, i32::from(*args));
        if *args {
            write_varint(&mut b, index + 1);
        }
        write_string(&mut b, name);
        if *args {
            b.put_u8(6);
            write_varint(&mut b, 0);
            write_string(&mut b, "args");
            write_varint(&mut b, 5);
            write_varint(&mut b, 2);
        }
        index += if *args { 2 } else { 1 };
    }
    write_varint(&mut b, 0);
    b
}
pub fn player_info(uuid: uuid::Uuid, name: &str) -> BytesMut {
    let mut b = packet(0x44);
    b.put_u8(0x0d);
    write_varint(&mut b, 1);
    b.extend_from_slice(uuid.as_bytes());
    write_string(&mut b, name);
    write_varint(&mut b, 0);
    write_varint(&mut b, 2);
    write_varint(&mut b, 1);
    b
}

const PALETTE: [i32; 9] = [0, 13280, 14836, 14837, 12690, 9526, 14831, 14838, 2137];

fn floor_tile(x: i32, z: i32) -> u64 {
    let dx = (x - 8).abs();
    let dz = (z - 8).abs();
    let radius = dx.max(dz);
    if dx == 6 && dz == 6 {
        4
    } else if radius == 6 {
        3
    } else if radius == 7
        || (radius > 7 && (dx == 0 || dz == 0))
        || x == -32
        || x == 47
        || z == -32
        || z == 47
    {
        2
    } else {
        1
    }
}

pub fn chunk(x: i32, z: i32) -> BytesMut {
    let mut b = packet(0x2c);
    b.put_i32(x);
    b.put_i32(z);
    write_varint(&mut b, 0);
    let mut sections = BytesMut::new();
    for section in 0..24 {
        let base_y = -64 + section * 16;
        let mut words = [0u64; 256];
        let mut count = 0i16;
        if (64..128).contains(&base_y) {
            for (w, word) in words.iter_mut().enumerate() {
                let (y, lz) = (base_y + w as i32 / 16, w as i32 % 16);
                for lx in 0..16 {
                    let (bx, bz) = (x * 16 + lx, z * 16 + lz);
                    let id = if y == 64 {
                        floor_tile(bx, bz)
                    } else {
                        super::parkour::block(bx, y, bz) as u64
                    };
                    if id != 0 {
                        count += 1;
                        *word |= id << (lx * 4);
                    }
                }
            }
        }
        if count > 0 {
            sections.put_i16(count);
            sections.put_u8(4);
            write_varint(&mut sections, PALETTE.len() as i32);
            for state in PALETTE {
                write_varint(&mut sections, state);
            }
            for word in words {
                sections.put_u64(word);
            }
        } else {
            sections.put_i16(0);
            sections.put_u8(0);
            write_varint(&mut sections, 0);
        }
        sections.put_u8(0);
        write_varint(&mut sections, 40);
    }
    write_varint(&mut b, sections.len() as i32);
    b.extend_from_slice(&sections);
    write_varint(&mut b, 0);
    write_varint(&mut b, 1);
    b.put_u64((1 << 26) - 1);
    write_varint(&mut b, 0);
    write_varint(&mut b, 0);
    write_varint(&mut b, 1);
    b.put_u64((1 << 26) - 1);
    write_varint(&mut b, 26);
    for _ in 0..26 {
        write_varint(&mut b, 2048);
        b.extend_from_slice(&[255; 2048]);
    }
    write_varint(&mut b, 0);
    b
}
pub fn initial(uuid: uuid::Uuid, name: &str) -> Vec<BytesMut> {
    let mut packets = vec![login(), player_info(uuid, name), commands()];
    let mut abilities = packet(0x3e);
    abilities.put_u8(1);
    abilities.put_f32(0.05);
    abilities.put_f32(0.1);
    packets.push(abilities);

    let mut attributes = packet(0x81);
    write_varint(&mut attributes, 1);
    write_varint(&mut attributes, 3);
    for (key, value) in [(22, 0.1), (15, 0.42), (28, 0.6)] {
        write_varint(&mut attributes, key);
        attributes.put_f64(value);
        write_varint(&mut attributes, 0);
    }
    packets.push(attributes);
    let mut center = packet(0x5c);
    write_varint(&mut center, 0);
    write_varint(&mut center, 0);
    packets.push(center);
    let mut ready = packet(0x26);
    ready.put_u8(13);
    ready.put_f32(0.0);
    packets.push(ready);
    for x in -2..=2 {
        for z in -2..=2 {
            packets.push(chunk(x, z));
        }
    }
    packets.push(position(1));
    packets.extend(hologram());
    packets
}

const HOLOGRAM_ID: i32 = 1_000_000;
const HOLOGRAM_POS: [f64; 3] = [8.5, 65.0, 11.302];

fn hologram_text() -> crate::protocol::nbt::Tag {
    use crate::ui::theme::{self, text, ACCENT, MUTED, TEXT};
    let nl = || text("\n", TEXT);
    let row = |cmd: &str, what: &str| {
        vec![nl(), text(cmd, ACCENT), text(" ", TEXT), text(what, MUTED)]
    };
    let mut parts = vec![
        theme::brand(),
        nl(),
        text("Привет! Ты в лобби прокси.", TEXT),
        nl(),
    ];
    parts.extend(row("/register", "или /login для входа"));
    parts.extend(row("/connect <адрес>", "зайти на сервер"));
    parts.extend(row("/bots connect <кол-во> <мс> <адрес>", "запустить ботов"));
    parts.extend(row("/omar", "меню"));
    parts.extend(row("/help", "все команды"));
    theme::join(parts)
}

pub fn hologram() -> Vec<BytesMut> {
    let mut spawn = packet(0x01);
    write_varint(&mut spawn, HOLOGRAM_ID);
    spawn.extend_from_slice(
        uuid::Uuid::from_u128(0x0a1a_0b0b_4c4c_4d4d_8e8e_0f0f_1010_1111).as_bytes(),
    );
    write_varint(&mut spawn, 131);
    for v in HOLOGRAM_POS {
        spawn.put_f64(v);
    }
    spawn.put_u8(0);
    spawn.extend_from_slice(&[0, 0, 0]);
    write_varint(&mut spawn, 0);

    let mut data = packet(0x61);
    write_varint(&mut data, HOLOGRAM_ID);
    data.put_u8(15);
    write_varint(&mut data, 0);
    data.put_u8(3);
    data.put_u8(23);
    write_varint(&mut data, 5);
    crate::protocol::nbt::write(&mut data, &hologram_text());
    data.put_u8(24);
    write_varint(&mut data, 1);
    write_varint(&mut data, 400);
    data.put_u8(27);
    write_varint(&mut data, 0);
    data.put_u8(1);
    data.put_u8(0xff);
    vec![spawn, data]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn chunk_sections_have_implicit_palette_lengths() {
        let b = chunk(2, 2);
        let mut c = Cursor::new(&b[10..]);
        let size = read_varint(&mut c).unwrap() as usize;
        assert_eq!(size, 23 * 6 + 2071);
    }
    #[test]
    fn command_tree_contains_spawn() {
        assert!(commands().windows(5).any(|s| s == b"spawn"));
    }
}
