
pub mod chunk;
mod commands;
pub mod data;
pub mod io;
mod item;
mod metadata;
pub mod text;

use crate::protocol::{nbt, packet, write_string, write_varint};
use anyhow::Result;
use bytes::{BufMut, BytesMut};
use data::Data;
use io::R;
use std::collections::{HashMap, HashSet};

pub const PROTOCOL: i32 = 754;
const MAX_TEXT: usize = 262144;
const LIGHT_CACHE: usize = 4096;

#[derive(Default)]
pub struct Output {
    pub client: Vec<BytesMut>,
    pub server: Vec<BytesMut>,
    pub deferred: Vec<BytesMut>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Phase {
    Login,
    Configuring,
    Play,
}

pub struct Translation {
    d: &'static Data,
    phase: Phase,
    held: Vec<BytesMut>,
    held_server: Vec<BytesMut>,
    player_id: i32,
    world: String,
    biomes: Vec<i32>,
    loaded: HashSet<(i32, i32)>,
    light: HashMap<(i32, i32), BytesMut>,
    entities: HashMap<i32, i32>,
    windows: HashMap<i32, Vec<Vec<u8>>>,
    action: i16,
    state_id: i32,
    sneaking: bool,
    seed: i64,
}

fn copy(id: i32, r: &mut R) -> BytesMut {
    let mut b = packet(id);
    b.extend_from_slice(r.rest());
    b
}

fn json_nbt(b: &mut BytesMut, r: &mut R) -> Result<()> {
    nbt::write(b, &text::json(&r.string(MAX_TEXT)?));
    Ok(())
}

fn position(v: i64) -> (i32, i32, i32) {
    ((v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32)
}

fn velocity(r: &mut R) -> Result<[f64; 3]> {
    Ok([r.i16()?, r.i16()?, r.i16()?].map(|v| f64::from(v) / 8000.0))
}

impl Translation {
    pub fn new() -> Result<Self> {
        Ok(Self {
            d: data::get()?,
            phase: Phase::Login,
            held: Vec::new(),
            held_server: Vec::new(),
            player_id: 0,
            world: "minecraft:overworld".into(),
            biomes: Vec::new(),
            loaded: HashSet::new(),
            light: HashMap::new(),
            entities: HashMap::new(),
            windows: HashMap::new(),
            action: 0,
            state_id: 0,
            sneaking: false,
            seed: 0x5DEECE66D,
        })
    }

    pub fn translate(&mut self, p: &[u8], from_server: bool) -> Result<Output> {
        let mut r = R::new(p);
        let id = r.varint()?;
        let mut out = Output::default();
        if from_server {
            let mut client = Vec::new();
            match id {
                0x24 => {
                    let play = self.join(&mut r)?;
                    out.client.extend(self.d.configuration.iter().cloned());
                    out.server = std::mem::take(&mut self.held_server);
                    self.held.extend(play);
                    self.phase = Phase::Configuring;
                    return Ok(out);
                }
                0x19 if self.phase != Phase::Play => {
                    let mut b = packet(2);
                    json_nbt(&mut b, &mut r)?;
                    out.client.push(b);
                    return Ok(out);
                }
                _ => self.clientbound(id, &mut r, &mut client, &mut out.server)?,
            }
            if self.phase == Phase::Play {
                out.client = client;
            } else {
                self.held.extend(client);
            }
        } else if self.phase == Phase::Play {
            self.serverbound(id, &mut r, &mut out)?;
        } else {
            let frame = match id {
                0 => Some(self.settings(&mut r)?),
                2 => Some(copy(0x0b, &mut r)),
                3 if self.phase == Phase::Configuring => {
                    self.phase = Phase::Play;
                    out.deferred = std::mem::take(&mut self.held);
                    None
                }
                _ => None,
            };
            if let Some(frame) = frame {
                if self.phase == Phase::Login {
                    if self.held_server.len() < 64 {
                        self.held_server.push(frame);
                    }
                } else {
                    out.server.push(frame);
                }
            }
        }
        Ok(out)
    }

    fn next_seed(&mut self) -> i64 {
        self.seed = self.seed.wrapping_mul(0x5DEECE66D).wrapping_add(11);
        self.seed
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_info(
        &mut self,
        b: &mut BytesMut,
        dimension: Option<nbt::Tag>,
        world: String,
        seed: i64,
        mode: u8,
        previous: u8,
        debug: bool,
        flat: bool,
    ) {
        let effects = dimension
            .as_ref()
            .and_then(|t| nbt_string(t, "effects"))
            .unwrap_or_else(|| "minecraft:overworld".into());
        write_varint(b, self.d.dimension_type(&effects));
        write_string(b, &world);
        b.put_i64(seed);
        b.put_u8(mode);
        b.put_u8(previous);
        io::bool(b, debug);
        io::bool(b, flat);
        b.put_u8(0);
        write_varint(b, 0);
        write_varint(b, 63);
        self.world = world;
    }

    fn reset_world(&mut self) {
        self.loaded.clear();
        self.light.clear();
        self.entities.clear();
    }

    fn join(&mut self, r: &mut R) -> Result<Vec<BytesMut>> {
        self.player_id = r.i32()?;
        let hardcore = r.bool()?;
        let mode = r.u8()?;
        let previous = r.u8()?;
        let worlds = r.len(1024)?;
        let mut names = Vec::with_capacity(worlds);
        for _ in 0..worlds {
            names.push(r.string(32767)?);
        }
        let codec = r.legacy_nbt()?;
        self.biomes = self.biome_table(codec.as_ref());
        let dimension = r.legacy_nbt()?;
        let world = r.string(32767)?;
        let seed = r.i64()?;
        let max_players = r.varint()?;
        let view = r.varint()?;
        let reduced = r.bool()?;
        let respawn_screen = r.bool()?;
        let debug = r.bool()?;
        let flat = r.bool()?;
        let mut b = packet(0x30);
        b.put_i32(self.player_id);
        io::bool(&mut b, hardcore);
        write_varint(&mut b, names.len() as i32);
        for n in &names {
            write_string(&mut b, n);
        }
        write_varint(&mut b, max_players);
        write_varint(&mut b, view);
        write_varint(&mut b, view);
        io::bool(&mut b, reduced);
        io::bool(&mut b, respawn_screen);
        io::bool(&mut b, false);
        self.spawn_info(&mut b, dimension, world, seed, mode, previous, debug, flat);
        io::bool(&mut b, false);
        self.reset_world();
        Ok(vec![b, chunks_start()])
    }

    fn biome_table(&self, codec: Option<&nbt::Tag>) -> Vec<i32> {
        let mut table = Vec::new();
        let field = |t: &nbt::Tag, key: &str| match t {
            nbt::Tag::Compound(f) => f
                .iter()
                .find(|(k, _)| k == key.as_bytes())
                .map(|(_, v)| v.clone()),
            _ => None,
        };
        let entries = codec
            .and_then(|c| field(c, "minecraft:worldgen/biome"))
            .and_then(|b| field(&b, "value"));
        if let Some(nbt::Tag::List(_, entries)) = entries {
            for e in entries {
                if let (Some(nbt::Tag::String(name)), Some(nbt::Tag::Int(id))) =
                    (field(&e, "name"), field(&e, "id"))
                {
                    if (0..4096).contains(&id) {
                        let id = id as usize;
                        if table.len() <= id {
                            table.resize(id + 1, self.d.biome("plains"));
                        }
                        table[id] = self.d.biome(&text::from_mutf8(&name));
                    }
                }
            }
        }
        table
    }

    fn settings(&self, r: &mut R) -> Result<BytesMut> {
        let mut b = packet(0x05);
        write_string(&mut b, &r.string(16)?);
        b.put_i8(r.i8()?);
        write_varint(&mut b, r.varint()?);
        b.put_u8(r.u8()?);
        b.put_u8(r.u8()?);
        write_varint(&mut b, r.varint()?);
        Ok(b)
    }

    fn slots(&mut self, window: i32) -> &mut Vec<Vec<u8>> {
        self.windows.entry(window).or_default()
    }

    fn clientbound(
        &mut self,
        id: i32,
        r: &mut R,
        client: &mut Vec<BytesMut>,
        server: &mut Vec<BytesMut>,
    ) -> Result<()> {
        let d = self.d;
        let out = match id {
            0x00 => {
                let eid = r.varint()?;
                let uuid = r.uuid()?;
                let kind = r.varint()?;
                let Some(new) = d.entity(kind) else { return Ok(()) };
                let pos = [r.f64()?, r.f64()?, r.f64()?];
                let pitch = r.u8()?;
                let yaw = r.u8()?;
                let mut data = r.i32()?;
                let vel = velocity(r)?;
                if d.class(new) & data::FALLING_BLOCK != 0 {
                    data = d.state(data);
                }
                self.entities.insert(eid, new);
                spawn(eid, &uuid, new, pos, vel, pitch, yaw, yaw, data)
            }
            0x01 => {
                let eid = r.varint()?;
                let pos = [r.f64()?, r.f64()?, r.f64()?];
                r.i16()?;
                let Some(kind) = d.id("entity_type", "experience_orb") else { return Ok(()) };
                self.entities.insert(eid, kind);
                spawn(eid, &fake_uuid(eid), kind, pos, [0.0; 3], 0, 0, 0, 0)
            }
            0x02 => {
                let eid = r.varint()?;
                let uuid = r.uuid()?;
                let kind = r.varint()?;
                let Some(new) = d.entity(kind) else { return Ok(()) };
                let pos = [r.f64()?, r.f64()?, r.f64()?];
                let yaw = r.u8()?;
                let pitch = r.u8()?;
                let head = r.u8()?;
                let vel = velocity(r)?;
                self.entities.insert(eid, new);
                spawn(eid, &uuid, new, pos, vel, pitch, yaw, head, 0)
            }
            0x03 => {
                let eid = r.varint()?;
                let uuid = r.uuid()?;
                r.varint()?;
                let (x, y, z) = position(r.i64()?);
                let dir = match r.u8()? {
                    0 => 3,
                    1 => 4,
                    2 => 2,
                    _ => 5,
                };
                let Some(kind) = d.id("entity_type", "painting") else { return Ok(()) };
                self.entities.insert(eid, kind);
                let pos = [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5];
                spawn(eid, &uuid, kind, pos, [0.0; 3], 0, 0, 0, dir)
            }
            0x04 => {
                let eid = r.varint()?;
                let uuid = r.uuid()?;
                let pos = [r.f64()?, r.f64()?, r.f64()?];
                let yaw = r.u8()?;
                let pitch = r.u8()?;
                let Some(kind) = d.id("entity_type", "player") else { return Ok(()) };
                self.entities.insert(eid, kind);
                spawn(eid, &uuid, kind, pos, [0.0; 3], pitch, yaw, yaw, 0)
            }
            0x05 => {
                let eid = r.varint()?;
                let anim = r.u8()?;
                if anim == 1 {
                    let mut b = packet(0x29);
                    write_varint(&mut b, eid);
                    b.put_f32(0.0);
                    b
                } else {
                    let mut b = packet(0x02);
                    write_varint(&mut b, eid);
                    b.put_u8(anim);
                    b
                }
            }
            0x07 => {
                let pos = r.i64()?;
                let state = r.varint()?;
                block_change(pos, d.state(state))
            }
            0x08 => copy(0x05, r),
            0x09 => {
                let pos = r.i64()?;
                r.u8()?;
                let Some(tag) = r.legacy_nbt()? else { return Ok(()) };
                let Some(name) = nbt_string(&tag, "id") else { return Ok(()) };
                let Some(kind) = d.id("block_entity_type", &name) else { return Ok(()) };
                let mut b = packet(0x06);
                b.put_i64(pos);
                write_varint(&mut b, kind);
                nbt::write(&mut b, &chunk::block_entity_nbt(&name, tag));
                b
            }
            0x0a => {
                let mut b = packet(0x07);
                b.put_i64(r.i64()?);
                b.put_u8(r.u8()?);
                b.put_u8(r.u8()?);
                let block = r.varint()?;
                write_varint(
                    &mut b,
                    d.block.get(block as usize).map_or(0, |&v| i32::from(v)),
                );
                b
            }
            0x0b => {
                let pos = r.i64()?;
                block_change(pos, d.state(r.varint()?))
            }
            0x0c => {
                let mut b = packet(0x09);
                b.extend_from_slice(&r.uuid()?);
                let action = r.varint()?;
                write_varint(&mut b, action);
                if action == 0 || action == 3 {
                    json_nbt(&mut b, r)?;
                }
                b.extend_from_slice(r.rest());
                b
            }
            0x0d => copy(0x0a, r),
            0x0e => {
                let mut b = packet(0x77);
                json_nbt(&mut b, r)?;
                let position = r.i8()?;
                io::bool(&mut b, position == 2);
                b
            }
            0x0f => {
                let mut b = packet(0x0f);
                for _ in 0..3 {
                    write_varint(&mut b, r.varint()?);
                }
                let n = r.len(65536)?;
                write_varint(&mut b, n as i32);
                for _ in 0..n {
                    write_string(&mut b, &r.string(32767)?);
                    if r.bool()? {
                        b.put_u8(1);
                        json_nbt(&mut b, r)?;
                    } else {
                        b.put_u8(0);
                    }
                }
                b
            }
            0x10 => match commands::convert(r, d) {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("1.16.5 command tree not converted: {e:#}");
                    commands::empty()
                }
            },
            0x11 => {
                let window = r.i8()?;
                let action = r.i16()?;
                if !r.bool()? {
                    let mut b = packet(0x07);
                    b.put_i8(window);
                    b.put_i16(action);
                    b.put_u8(1);
                    server.push(b);
                }
                return Ok(());
            }
            0x12 => {
                let mut b = packet(0x11);
                write_varint(&mut b, i32::from(r.u8()?));
                b
            }
            0x13 => {
                let window = i32::from(r.u8()?);
                let count = r.i16()?.max(0) as usize;
                self.state_id = self.state_id.wrapping_add(1);
                let mut b = packet(0x12);
                write_varint(&mut b, window);
                write_varint(&mut b, self.state_id);
                write_varint(&mut b, count as i32);
                let mut raw = Vec::with_capacity(count);
                for _ in 0..count {
                    let (slot, bytes) = item::read(r)?;
                    item::write(&mut b, slot.as_ref(), d);
                    raw.push(bytes);
                }
                write_varint(&mut b, 0);
                *self.slots(window) = raw;
                b
            }
            0x14 => {
                let mut b = packet(0x13);
                write_varint(&mut b, i32::from(r.u8()?));
                b.extend_from_slice(r.rest());
                b
            }
            0x15 => {
                let window = r.i8()?;
                let slot = r.i16()?;
                let (item, bytes) = item::read(r)?;
                if window == -1 && slot == -1 {
                    let mut b = packet(0x5e);
                    item::write(&mut b, item.as_ref(), d);
                    b
                } else if window == -2 {
                    let mut b = packet(0x6a);
                    write_varint(&mut b, i32::from(slot));
                    item::write(&mut b, item.as_ref(), d);
                    b
                } else {
                    let window = i32::from(window);
                    if let Ok(index) = usize::try_from(slot) {
                        let slots = self.slots(window);
                        if slots.len() <= index && index < 1024 {
                            slots.resize(index + 1, vec![0]);
                        }
                        if let Some(s) = slots.get_mut(index) {
                            *s = bytes;
                        }
                    }
                    self.state_id = self.state_id.wrapping_add(1);
                    let mut b = packet(0x14);
                    write_varint(&mut b, window);
                    write_varint(&mut b, self.state_id);
                    b.put_i16(slot);
                    item::write(&mut b, item.as_ref(), d);
                    b
                }
            }
            0x16 => {
                let item = r.varint()?;
                let mut b = packet(0x16);
                write_string(&mut b, &format!("minecraft:{}", d.item_name(d.item(item))));
                write_varint(&mut b, r.varint()?);
                b
            }
            0x17 => copy(0x18, r),
            0x18 => {
                let name = r.string(32767)?;
                let mut b = packet(0x73);
                write_varint(&mut b, 0);
                write_string(&mut b, &name);
                b.put_u8(0);
                b.extend_from_slice(r.rest());
                b.put_i64(self.next_seed());
                b
            }
            0x19 => {
                let mut b = packet(0x20);
                json_nbt(&mut b, r)?;
                b
            }
            0x1a => copy(0x22, r),
            0x1b => {
                let base = [r.f32()?, r.f32()?, r.f32()?].map(|v| v.floor() as i32);
                r.f32()?;
                let n = r.i32()?.clamp(0, 65536);
                for _ in 0..n {
                    let o = [r.i8()?, r.i8()?, r.i8()?];
                    let (x, y, z) = (
                        base[0] + i32::from(o[0]),
                        base[1] + i32::from(o[1]),
                        base[2] + i32::from(o[2]),
                    );
                    let pos = ((i64::from(x) & 0x3ffffff) << 38)
                        | ((i64::from(z) & 0x3ffffff) << 12)
                        | (i64::from(y) & 0xfff);
                    client.push(block_change(pos, 0));
                }
                return Ok(());
            }
            0x1c => {
                let x = r.i32()?;
                let z = r.i32()?;
                self.loaded.remove(&(x, z));
                self.light.remove(&(x, z));
                let mut b = packet(0x25);
                b.put_i32(z);
                b.put_i32(x);
                b
            }
            0x1d => copy(0x26, r),
            0x1e => {
                let mut b = packet(0x28);
                write_varint(&mut b, i32::from(r.u8()?));
                b.extend_from_slice(r.rest());
                b
            }
            0x1f => copy(0x2b, r),
            0x20 => {
                let light = &mut self.light;
                match chunk::convert(r, d, &self.biomes, |x, z| {
                    light.remove(&(x, z)).unwrap_or_else(chunk::empty_light)
                })? {
                    chunk::Chunk::Full { x, z, packet } => {
                        self.loaded.insert((x, z));
                        packet
                    }
                    chunk::Chunk::Partial(packets) => {
                        client.extend(packets);
                        return Ok(());
                    }
                }
            }
            0x21 => {
                let effect = r.i32()?;
                let pos = r.i64()?;
                let mut data = r.i32()?;
                if effect == 2001 {
                    data = d.state(data);
                }
                let mut b = packet(0x2d);
                b.put_i32(effect);
                b.put_i64(pos);
                b.put_i32(data);
                b.extend_from_slice(r.rest());
                b
            }
            0x23 => {
                let (x, z, light) = chunk::light(r)?;
                if self.loaded.contains(&(x, z)) {
                    let mut b = packet(0x2f);
                    write_varint(&mut b, x);
                    write_varint(&mut b, z);
                    b.extend_from_slice(&light);
                    b
                } else {
                    if self.light.len() >= LIGHT_CACHE {
                        self.light.clear();
                    }
                    self.light.insert((x, z), light);
                    return Ok(());
                }
            }
            0x25 => {
                let mut b = packet(0x31);
                write_varint(&mut b, r.varint()?);
                b.put_i8(r.i8()?);
                r.bool()?;
                b.put_u8(r.u8()?);
                let icons = r.len(4096)?;
                for _ in 0..icons {
                    r.varint()?;
                    r.take(3)?;
                    if r.bool()? {
                        r.string(MAX_TEXT)?;
                    }
                }
                b.put_u8(0);
                b.extend_from_slice(r.rest());
                b
            }
            0x27 => copy(0x33, r),
            0x28 => copy(0x34, r),
            0x29 => copy(0x36, r),
            0x2b => copy(0x37, r),
            0x2c => copy(0x38, r),
            0x2d => {
                let window = r.varint()?;
                let kind = r.varint()?;
                let Some(&menu) = d.menu.get(kind as usize) else { return Ok(()) };
                self.windows.remove(&window);
                let mut b = packet(0x39);
                write_varint(&mut b, window);
                write_varint(&mut b, i32::from(menu));
                json_nbt(&mut b, r)?;
                b
            }
            0x2e => {
                let mut b = packet(0x3a);
                b.put_i64(r.i64()?);
                b.put_u8(1);
                b
            }
            0x30 => copy(0x3e, r),
            0x31 => match r.varint()? {
                0 => packet(0x41),
                1 => {
                    let mut b = packet(0x40);
                    write_varint(&mut b, r.varint()?);
                    b
                }
                _ => {
                    let mut b = packet(0x42);
                    write_varint(&mut b, r.varint()?);
                    r.i32()?;
                    json_nbt(&mut b, r)?;
                    b
                }
            },
            0x32 => player_info(r)?,
            0x33 => copy(0x45, r),
            0x34 => {
                let pos = [r.f64()?, r.f64()?, r.f64()?];
                let rot = [r.f32()?, r.f32()?];
                let flags = u32::from(r.u8()?) & 0x1f;
                let teleport = r.varint()?;
                let mut b = packet(0x46);
                write_varint(&mut b, teleport);
                for v in pos {
                    b.put_f64(v);
                }
                for _ in 0..3 {
                    b.put_f64(0.0);
                }
                b.put_f32(rot[0]);
                b.put_f32(rot[1]);
                b.put_u32(flags | (flags & 7) << 5);
                b
            }
            0x36 => {
                let n = r.len(65536)?;
                let mut b = packet(0x4b);
                write_varint(&mut b, n as i32);
                for _ in 0..n {
                    let eid = r.varint()?;
                    self.entities.remove(&eid);
                    write_varint(&mut b, eid);
                }
                b
            }
            0x37 => {
                let mut b = packet(0x4c);
                write_varint(&mut b, r.varint()?);
                let Some(effect) = effect(d, r.u8()?) else { return Ok(()) };
                write_varint(&mut b, effect);
                b
            }
            0x38 => {
                let url = r.string(32767)?;
                let hash = r.string(40)?;
                let mut b = packet(0x4f);
                b.extend_from_slice(&md5::compute(url.as_bytes()).0);
                write_string(&mut b, &url);
                write_string(&mut b, &hash);
                b.put_u8(0);
                b.put_u8(0);
                b
            }
            0x39 => {
                let mut b = packet(0x50);
                let dimension = r.legacy_nbt()?;
                let world = r.string(32767)?;
                let seed = r.i64()?;
                let (mode, previous) = (r.u8()?, r.u8()?);
                let (debug, flat) = (r.bool()?, r.bool()?);
                self.spawn_info(&mut b, dimension, world, seed, mode, previous, debug, flat);
                let keep = r.bool()?;
                b.put_u8(if keep { 3 } else { 0 });
                self.reset_world();
                client.push(b);
                chunks_start()
            }
            0x3a => copy(0x51, r),
            0x3b => {
                let mut b = packet(0x52);
                b.put_i64(r.i64()?);
                r.bool()?;
                let n = r.len(4096)?;
                write_varint(&mut b, n as i32);
                for _ in 0..n {
                    let record = r.varlong()?;
                    let state = d.state((record >> 12) as i32);
                    io::varlong(&mut b, (i64::from(state) << 12) | (record & 0xfff));
                }
                b
            }
            0x3d => {
                let action = r.varint()?;
                match action {
                    0 => copy(0x58, r),
                    1 => copy(0x57, r),
                    2 => copy(0x56, r),
                    3 => {
                        let mut b = packet(0x2a);
                        for _ in 0..4 {
                            b.put_f64(r.f64()?);
                        }
                        io::varlong(&mut b, r.varlong()?);
                        write_varint(&mut b, r.varint()?);
                        let time = r.varint()?;
                        let blocks = r.varint()?;
                        write_varint(&mut b, blocks);
                        write_varint(&mut b, time);
                        b
                    }
                    4 => copy(0x59, r),
                    5 => copy(0x5a, r),
                    _ => return Ok(()),
                }
            }
            0x3e => copy(0x5b, r),
            0x3f => {
                let mut b = packet(0x67);
                write_varint(&mut b, i32::from(r.i8()?));
                b
            }
            0x40 => copy(0x5c, r),
            0x41 => copy(0x5d, r),
            0x42 => {
                let mut b = packet(0x5f);
                write_string(&mut b, &self.world);
                b.put_i64(r.i64()?);
                b.put_f32(if r.remaining() >= 4 { r.f32()? } else { 0.0 });
                b.put_f32(0.0);
                b
            }
            0x43 => {
                let mut b = packet(0x60);
                write_varint(&mut b, i32::from(r.i8()?));
                b.extend_from_slice(r.rest());
                b
            }
            0x44 => {
                let eid = r.varint()?;
                let class = if eid == self.player_id {
                    data::LIVING | data::PLAYER
                } else {
                    self.entities.get(&eid).map_or(0, |&t| d.class(t))
                };
                let entries = metadata::convert(r, class, d)?;
                if entries.is_empty() {
                    return Ok(());
                }
                let mut b = packet(0x61);
                write_varint(&mut b, eid);
                b.extend_from_slice(&entries);
                b.put_u8(0xff);
                b
            }
            0x45 => copy(0x62, r),
            0x46 => {
                let mut b = packet(0x63);
                write_varint(&mut b, r.varint()?);
                io::lp_vec3(&mut b, velocity(r)?);
                b
            }
            0x47 => {
                let mut b = packet(0x64);
                write_varint(&mut b, r.varint()?);
                loop {
                    let slot = r.u8()?;
                    b.put_u8(slot);
                    let (item, _) = item::read(r)?;
                    item::write(&mut b, item.as_ref(), d);
                    if slot & 0x80 == 0 {
                        break;
                    }
                }
                b
            }
            0x48 => copy(0x65, r),
            0x49 => copy(0x66, r),
            0x4a => {
                let mut b = packet(0x68);
                write_string(&mut b, &r.string(32767)?);
                let action = r.i8()?;
                b.put_i8(action);
                if action == 0 || action == 2 {
                    json_nbt(&mut b, r)?;
                    write_varint(&mut b, r.varint()?);
                    b.put_u8(0);
                }
                b
            }
            0x4b => copy(0x69, r),
            0x4c => teams(r)?,
            0x4d => {
                let entity = r.string(32767)?;
                let action = r.varint()?;
                let objective = r.string(32767)?;
                if action == 1 {
                    let mut b = packet(0x4d);
                    write_string(&mut b, &entity);
                    if objective.is_empty() {
                        b.put_u8(0);
                    } else {
                        b.put_u8(1);
                        write_string(&mut b, &objective);
                    }
                    b
                } else {
                    let mut b = packet(0x6c);
                    write_string(&mut b, &entity);
                    write_string(&mut b, &objective);
                    write_varint(&mut b, r.varint()?);
                    b.put_u8(0);
                    b.put_u8(0);
                    b
                }
            }
            0x4e => {
                let mut b = packet(0x6f);
                b.put_i64(r.i64()?);
                let time = r.i64()?;
                b.put_i64(time.wrapping_abs());
                io::bool(&mut b, time >= 0);
                b
            }
            0x4f => match r.varint()? {
                0 => {
                    let mut b = packet(0x70);
                    json_nbt(&mut b, r)?;
                    b
                }
                1 => {
                    let mut b = packet(0x6e);
                    json_nbt(&mut b, r)?;
                    b
                }
                2 => {
                    let mut b = packet(0x55);
                    json_nbt(&mut b, r)?;
                    b
                }
                3 => copy(0x71, r),
                4 => {
                    let mut b = packet(0x0e);
                    b.put_u8(0);
                    b
                }
                _ => {
                    let mut b = packet(0x0e);
                    b.put_u8(1);
                    b
                }
            },
            0x50 | 0x51 => {
                let Some(sound) = d.sound(r.varint()?) else { return Ok(()) };
                let mut b = packet(if id == 0x50 { 0x72 } else { 0x73 });
                write_varint(&mut b, sound + 1);
                b.extend_from_slice(r.rest());
                b.put_i64(self.next_seed());
                b
            }
            0x52 => copy(0x75, r),
            0x53 => {
                let mut b = packet(0x78);
                json_nbt(&mut b, r)?;
                json_nbt(&mut b, r)?;
                b
            }
            0x55 => copy(0x7a, r),
            0x56 => {
                let mut b = packet(0x7b);
                write_varint(&mut b, r.varint()?);
                for _ in 0..3 {
                    b.put_f64(r.f64()?);
                }
                for _ in 0..3 {
                    b.put_f64(0.0);
                }
                let yaw = f32::from(r.u8()?) * 360.0 / 256.0;
                let pitch = f32::from(r.i8()?) * 360.0 / 256.0;
                b.put_f32(yaw);
                b.put_f32(pitch);
                b.put_u32(32 | 64 | 128);
                io::bool(&mut b, r.bool()?);
                b
            }
            0x58 => attributes(r, d)?,
            0x59 => {
                let mut b = packet(0x82);
                write_varint(&mut b, r.varint()?);
                let Some(effect) = effect(d, r.u8()?) else { return Ok(()) };
                write_varint(&mut b, effect);
                write_varint(&mut b, i32::from(r.u8()?));
                write_varint(&mut b, r.varint()?);
                b.put_u8(r.u8()?);
                b
            }
            _ => return Ok(()),
        };
        client.push(out);
        Ok(())
    }

    fn serverbound(&mut self, id: i32, r: &mut R, out: &mut Output) -> Result<()> {
        let d = self.d;
        let b = match id {
            0x00 => copy(0x00, r),
            0x03 => copy(0x02, r),
            0x06 | 0x07 => {
                let mut b = packet(0x03);
                let command = r.string(32767)?;
                let mut message = format!("/{command}");
                truncate(&mut message, 256);
                write_string(&mut b, &message);
                b
            }
            0x08 => {
                let mut b = packet(0x03);
                let mut message = r.string(256)?;
                truncate(&mut message, 256);
                write_string(&mut b, &message);
                b
            }
            0x0b => copy(0x04, r),
            0x0d => self.settings(r)?,
            0x0e => copy(0x06, r),
            0x10 => {
                let mut b = packet(0x08);
                b.put_i8(r.varint()? as i8);
                b.put_i8(r.i8()?);
                b
            }
            0x11 => {
                let window = r.varint()?;
                r.varint()?;
                let slot = r.i16()?;
                let button = r.i8()?;
                let mode = r.varint()?;
                self.action = self.action.wrapping_add(1);
                let mut b = packet(0x09);
                b.put_u8(window as u8);
                b.put_i16(slot);
                b.put_i8(button);
                b.put_i16(self.action);
                write_varint(&mut b, mode);
                let clicked = usize::try_from(slot)
                    .ok()
                    .and_then(|s| self.windows.get(&window)?.get(s).cloned());
                b.extend_from_slice(&clicked.unwrap_or_else(|| vec![0]));
                b
            }
            0x12 => {
                let window = r.varint()?;
                self.windows.retain(|&w, _| w == 0);
                let mut b = packet(0x0a);
                b.put_u8(window as u8);
                b
            }
            0x15 => copy(0x0b, r),
            0x19 => copy(0x0e, r),
            0x1b => copy(0x10, r),
            0x1d | 0x1e => {
                let mut b = packet(if id == 0x1d { 0x12 } else { 0x13 });
                b.extend_from_slice(r.take(if id == 0x1d { 24 } else { 32 })?);
                b.put_u8(r.u8()? & 1);
                b
            }
            0x1f => {
                let mut b = packet(0x14);
                b.extend_from_slice(r.take(8)?);
                b.put_u8(r.u8()? & 1);
                b
            }
            0x20 => {
                let mut b = packet(0x15);
                b.put_u8(r.u8()? & 1);
                b
            }
            0x21 => {
                let mut b = packet(0x16);
                b.extend_from_slice(r.take(32)?);
                b
            }
            0x22 => copy(0x17, r),
            0x27 => copy(0x1a, r),
            0x28 => {
                let status = r.varint()?;
                let pos = r.i64()?;
                let face = r.i8()?;
                let sequence = r.varint()?;
                let mut b = packet(0x1b);
                write_varint(&mut b, status);
                b.put_i64(pos);
                b.put_i8(face);
                out.server.push(b);
                out.client.push(ack(sequence));
                return Ok(());
            }
            0x29 => {
                let eid = r.varint()?;
                let action = r.varint()?;
                let boost = r.varint()?;
                let mut b = packet(0x1c);
                write_varint(&mut b, eid);
                write_varint(&mut b, action + 2);
                write_varint(&mut b, boost);
                b
            }
            0x2a => {
                let input = r.u8()?;
                let axis = |pos: u8, neg: u8| {
                    (if input & pos != 0 { 0.98f32 } else { 0.0 })
                        - (if input & neg != 0 { 0.98 } else { 0.0 })
                };
                let shift = input & 0x20 != 0;
                if shift != self.sneaking {
                    self.sneaking = shift;
                    let mut b = packet(0x1c);
                    write_varint(&mut b, self.player_id);
                    write_varint(&mut b, if shift { 0 } else { 1 });
                    write_varint(&mut b, 0);
                    out.server.push(b);
                }
                let mut b = packet(0x1d);
                b.put_f32(axis(4, 8));
                b.put_f32(axis(1, 2));
                b.put_u8(u8::from(input & 0x10 != 0) | (u8::from(shift) << 1));
                b
            }
            0x2f => copy(0x20, r),
            0x30 => {
                r.uuid()?;
                let result = match r.varint()? {
                    v @ 0..=3 => v,
                    4 => return Ok(()),
                    7 => 1,
                    _ => 2,
                };
                let mut b = packet(0x21);
                write_varint(&mut b, result);
                b
            }
            0x31 => copy(0x22, r),
            0x32 => copy(0x23, r),
            0x34 => copy(0x25, r),
            0x37 => {
                let slot = r.i16()?;
                let mut b = packet(0x28);
                b.put_i16(slot);
                item::back(r, d, &mut b)?;
                b
            }
            0x3b => {
                let pos = r.i64()?;
                r.bool()?;
                let mut b = packet(0x2b);
                b.put_i64(pos);
                for _ in 0..4 {
                    write_string(&mut b, &r.string(384)?);
                }
                b
            }
            0x3c => copy(0x2c, r),
            0x3d => copy(0x2d, r),
            0x3f => {
                let mut b = packet(0x2e);
                write_varint(&mut b, r.varint()?);
                b.put_i64(r.i64()?);
                write_varint(&mut b, r.varint()?);
                b.extend_from_slice(r.take(13)?);
                r.bool()?;
                let sequence = r.varint()?;
                out.server.push(b);
                out.client.push(ack(sequence));
                return Ok(());
            }
            0x40 => {
                let mut b = packet(0x2f);
                write_varint(&mut b, r.varint()?);
                let sequence = r.varint()?;
                out.server.push(b);
                out.client.push(ack(sequence));
                return Ok(());
            }
            _ => return Ok(()),
        };
        out.server.push(b);
        Ok(())
    }
}

fn truncate(s: &mut String, max: usize) {
    if s.chars().count() > max {
        *s = s.chars().take(max).collect();
    }
}

fn ack(sequence: i32) -> BytesMut {
    let mut b = packet(0x04);
    write_varint(&mut b, sequence);
    b
}

fn chunks_start() -> BytesMut {
    let mut b = packet(0x26);
    b.put_u8(13);
    b.put_f32(0.0);
    b
}

fn effect(d: &Data, old: u8) -> Option<i32> {
    let index = usize::from(old).checked_sub(1)?;
    d.mob_effect
        .get(index)
        .filter(|&&v| v != data::NONE)
        .map(|&v| i32::from(v))
}

fn fake_uuid(eid: i32) -> [u8; 16] {
    let mut u = md5::compute(format!("omarproxy-entity-{eid}")).0;
    u[6] = (u[6] & 0x0f) | 0x30;
    u[8] = (u[8] & 0x3f) | 0x80;
    u
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    eid: i32,
    uuid: &[u8; 16],
    kind: i32,
    pos: [f64; 3],
    vel: [f64; 3],
    pitch: u8,
    yaw: u8,
    head: u8,
    data: i32,
) -> BytesMut {
    let mut b = packet(0x01);
    write_varint(&mut b, eid);
    b.extend_from_slice(uuid);
    write_varint(&mut b, kind);
    for v in pos {
        b.put_f64(v);
    }
    io::lp_vec3(&mut b, vel);
    b.put_u8(pitch);
    b.put_u8(yaw);
    b.put_u8(head);
    write_varint(&mut b, data);
    b
}

fn block_change(pos: i64, state: i32) -> BytesMut {
    let mut b = packet(0x08);
    b.put_i64(pos);
    write_varint(&mut b, state);
    b
}

fn nbt_string(t: &nbt::Tag, key: &str) -> Option<String> {
    match t {
        nbt::Tag::Compound(f) => f.iter().find(|(k, _)| k == key.as_bytes()).and_then(|(_, v)| match v {
            nbt::Tag::String(s) => Some(text::from_mutf8(s)),
            _ => None,
        }),
        _ => None,
    }
}

fn player_info(r: &mut R) -> Result<BytesMut> {
    let action = r.varint()?;
    let n = r.len(65536)?;
    if action == 4 {
        let mut b = packet(0x43);
        write_varint(&mut b, n as i32);
        for _ in 0..n {
            b.extend_from_slice(&r.uuid()?);
        }
        return Ok(b);
    }
    let mut b = packet(0x44);
    b.put_u8(match action {
        0 => 0x01 | 0x04 | 0x08 | 0x10 | 0x20,
        1 => 0x04,
        2 => 0x10,
        _ => 0x20,
    });
    write_varint(&mut b, n as i32);
    let display = |b: &mut BytesMut, r: &mut R| -> Result<()> {
        if r.bool()? {
            b.put_u8(1);
            json_nbt(b, r)?;
        } else {
            b.put_u8(0);
        }
        Ok(())
    };
    for _ in 0..n {
        b.extend_from_slice(&r.uuid()?);
        match action {
            0 => {
                write_string(&mut b, &r.string(16)?);
                let props = r.len(64)?;
                write_varint(&mut b, props as i32);
                for _ in 0..props {
                    write_string(&mut b, &r.string(32767)?);
                    write_string(&mut b, &r.string(32767)?);
                    if r.bool()? {
                        b.put_u8(1);
                        write_string(&mut b, &r.string(32767)?);
                    } else {
                        b.put_u8(0);
                    }
                }
                write_varint(&mut b, r.varint()?);
                b.put_u8(1);
                write_varint(&mut b, r.varint()?);
                display(&mut b, r)?;
            }
            1 | 2 => write_varint(&mut b, r.varint()?),
            _ => display(&mut b, r)?,
        }
    }
    Ok(b)
}

fn teams(r: &mut R) -> Result<BytesMut> {
    let mut b = packet(0x6b);
    write_string(&mut b, &r.string(32767)?);
    let mode = r.i8()?;
    b.put_i8(mode);
    if mode == 0 || mode == 2 {
        json_nbt(&mut b, r)?;
        b.put_u8(r.u8()?);
        write_varint(
            &mut b,
            match r.string(40)?.as_str() {
                "never" => 1,
                "hideForOtherTeams" => 2,
                "hideForOwnTeam" => 3,
                _ => 0,
            },
        );
        write_varint(
            &mut b,
            match r.string(40)?.as_str() {
                "never" => 1,
                "pushOtherTeams" => 2,
                "pushOwnTeam" => 3,
                _ => 0,
            },
        );
        write_varint(&mut b, r.varint()?);
        json_nbt(&mut b, r)?;
        json_nbt(&mut b, r)?;
    }
    if matches!(mode, 0 | 3 | 4) {
        b.extend_from_slice(r.rest());
    }
    Ok(b)
}

fn attributes(r: &mut R, d: &Data) -> Result<BytesMut> {
    let eid = r.varint()?;
    let n = r.i32()?.clamp(0, 1024);
    let mut entries = Vec::new();
    for _ in 0..n {
        let key = r.string(64)?;
        let value = r.f64()?;
        let mods = r.len(1024)?;
        let mut m = BytesMut::new();
        write_varint(&mut m, mods as i32);
        for _ in 0..mods {
            let uuid = uuid::Uuid::from_bytes(r.uuid()?);
            write_string(&mut m, &format!("minecraft:{uuid}"));
            m.put_f64(r.f64()?);
            m.put_i8(r.i8()?);
        }
        let name = key.rsplit('.').next().unwrap_or(&key);
        if let Some(id) = d.id("attribute", name) {
            entries.push((id, value, m));
        }
    }
    let mut b = packet(0x81);
    write_varint(&mut b, eid);
    write_varint(&mut b, entries.len() as i32);
    for (id, value, m) in entries {
        write_varint(&mut b, id);
        b.put_f64(value);
        b.extend_from_slice(&m);
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions() {
        let (x, y, z) = (-5i64, 70i64, 123456i64);
        let v = ((x & 0x3ffffff) << 38) | ((z & 0x3ffffff) << 12) | (y & 0xfff);
        assert_eq!(position(v), (-5, 70, 123456));
    }
    #[test]
    fn holds_play_until_configured() {
        let mut t = Translation::new().unwrap();
        let mut keep = packet(0x1f);
        keep.put_i64(7);
        let out = t.translate(&keep, true).unwrap();
        assert!(out.client.is_empty());
        t.phase = Phase::Configuring;
        let out = t.translate(&packet(3), false).unwrap();
        assert_eq!(out.deferred.len(), 1);
        assert_eq!(id(&out.deferred[0]), 0x2b);
        let out = t.translate(&keep, true).unwrap();
        assert_eq!(out.client.len(), 1);
    }
    fn id(p: &[u8]) -> i32 {
        crate::protocol::id(p).unwrap()
    }
}
