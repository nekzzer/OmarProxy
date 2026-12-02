use super::world::Aabb;
use crate::protocol::{nbt, read_varint};
use anyhow::{bail, ensure, Context, Result};
use bytes::Buf;
use pumbo_protocol::ProtocolVersion;
use std::{collections::HashMap, io::Cursor, sync::OnceLock};

const DATA: &str = include_str!("../../data/bot_entities.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum CollisionKind {
    Push,
    Solid,
    Platform,
}

#[derive(Clone, Copy)]
struct EntityType {
    size: [f32; 2],
    collision: CollisionKind,
    player_shape: bool,
}

fn entity_types(protocol: i32) -> Result<&'static [Option<EntityType>]> {
    static V774: OnceLock<Vec<Option<EntityType>>> = OnceLock::new();
    static V777: OnceLock<Vec<Option<EntityType>>> = OnceLock::new();
    let slot = if protocol == 774 { &V774 } else { &V777 };
    if let Some(types) = slot.get() {
        return Ok(types);
    }
    let tables = pumbo_data::tables(ProtocolVersion(protocol))?;
    let registry = tables
        .registry("entity_type")
        .context("missing entity types")?;
    let mut types = vec![None; registry.len()];
    for line in DATA.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split_ascii_whitespace();
        let source: i32 = fields
            .next()
            .context("entity dimension protocol")?
            .parse()?;
        if source > protocol {
            continue;
        }
        let name = fields.next().context("entity dimension type")?;
        let Some(id) = registry.id(name) else {
            continue;
        };
        let size = [
            fields.next().context("entity width")?.parse()?,
            fields.next().context("entity height")?.parse()?,
        ];
        let collision = match fields.next() {
            Some("push") => CollisionKind::Push,
            Some("solid") => CollisionKind::Solid,
            Some("platform") => CollisionKind::Platform,
            _ => bail!("unknown entity collision type"),
        };
        types[id as usize] = Some(EntityType {
            size,
            collision,
            player_shape: matches!(name, "player" | "mannequin"),
        });
    }
    Ok(slot.get_or_init(|| types))
}

pub fn player_size(pose: i32) -> [f32; 2] {
    match pose {
        1 | 3 | 4 => [0.6, 0.6],
        2 | 7 => [0.2, 0.2],
        5 => [0.6, 1.5],
        _ => [0.6, 1.8],
    }
}

pub fn bounds([x, y, z]: [f64; 3], [width, height]: [f32; 2]) -> Aabb {
    let r = f64::from(width) * 0.5;
    [x - r, y, z - r, x + r, y + f64::from(height), z + r]
}

struct Entity {
    kind: EntityType,
    pos: [f64; 3],
    pose: i32,
    scale: f32,
}

#[derive(Clone, Copy)]
pub struct Collider {
    pub pos: [f64; 3],
    pub bounds: Aabb,
    pub solid: bool,
    pub push: bool,
}

#[derive(Default)]
pub struct Entities {
    entries: HashMap<i32, Entity>,
    vehicles: HashMap<i32, i32>,
}

pub enum Movement {
    Relative,
    Sync,
    Teleport,
}

#[derive(Default)]
pub struct Metadata {
    pub flags: Option<u8>,
    pub pose: Option<i32>,
    pub no_gravity: Option<bool>,
    pub air: Option<i32>,
    pub living_flags: Option<u8>,
}

impl Entities {
    pub fn spawn(&mut self, c: &mut Cursor<&[u8]>, protocol: i32) -> Result<()> {
        let id = read_varint(c)?;
        ensure!(c.remaining() >= 16, "truncated entity UUID");
        c.advance(16);
        let kind = read_varint(c)?;
        let pos = read_position(c)?;
        let kind = entity_types(protocol)?
            .get(kind as usize)
            .copied()
            .flatten();
        if let Some(kind) = kind.filter(|_| pos.iter().all(|v| v.is_finite())) {
            self.entries.insert(
                id,
                Entity {
                    kind,
                    pos,
                    pose: 0,
                    scale: 1.0,
                },
            );
        } else {
            self.entries.remove(&id);
        }
        Ok(())
    }

    pub fn movement(&mut self, c: &mut Cursor<&[u8]>, protocol: i32, kind: Movement) -> Result<()> {
        let id = read_varint(c)?;
        let Some(entity) = self.entries.get_mut(&id) else {
            return Ok(());
        };
        let pos = match kind {
            Movement::Relative => read_relative_position(c, protocol, entity.pos)?,
            Movement::Sync if protocol >= 777 => read_position_path(c)?,
            Movement::Sync => read_position(c)?,
            Movement::Teleport => {
                let mut pos = read_position(c)?;
                ensure!(c.remaining() >= 36, "truncated entity teleport");
                c.advance(32);
                let flags = c.get_i32();
                for (i, value) in pos.iter_mut().enumerate() {
                    if flags & (1 << i) != 0 {
                        *value += entity.pos[i];
                    }
                }
                pos
            }
        };
        if pos.iter().all(|v| v.is_finite()) {
            entity.pos = pos;
        }
        Ok(())
    }

    pub fn remove(&mut self, c: &mut Cursor<&[u8]>) -> Result<()> {
        let count = read_count(c, 1)?;
        for _ in 0..count {
            let id = read_varint(c)?;
            self.entries.remove(&id);
            self.vehicles.remove(&id);
            self.vehicles.retain(|_, vehicle| *vehicle != id);
        }
        Ok(())
    }

    pub fn set_passengers(&mut self, c: &mut Cursor<&[u8]>) -> Result<()> {
        let vehicle = read_varint(c)?;
        let count = read_count(c, 1)?;
        self.vehicles.retain(|_, ridden| *ridden != vehicle);
        for _ in 0..count {
            let passenger = read_varint(c)?;
            self.vehicles.insert(passenger, vehicle);
        }
        Ok(())
    }

    pub fn metadata(&mut self, c: &mut Cursor<&[u8]>, local_id: i32) -> Result<Option<Metadata>> {
        let id = read_varint(c)?;
        if id == local_id {
            return Ok(Some(read_metadata(c)?));
        }
        if let Some(entity) = self.entries.get_mut(&id) {
            let data = read_metadata(c)?;
            if let Some(pose) = data.pose {
                entity.pose = pose;
            }
        }
        Ok(None)
    }

    pub fn tracks(&self, id: i32) -> bool {
        self.entries.contains_key(&id)
    }

    pub fn set_scale(&mut self, id: i32, scale: f32) {
        if let Some(entity) = self.entries.get_mut(&id) {
            entity.scale = scale;
        }
    }

    pub fn riding(&self, id: i32) -> bool {
        self.vehicles.contains_key(&id)
    }

    pub fn vehicle_position(&self, id: i32) -> Option<[f64; 3]> {
        let vehicle = self.entries.get(self.vehicles.get(&id)?)?;
        let height = if vehicle.kind.player_shape {
            player_size(vehicle.pose)[1]
        } else {
            vehicle.kind.size[1]
        };
        let [x, y, z] = vehicle.pos;
        Some([x, y + f64::from(height * vehicle.scale) * 0.75, z])
    }

    fn root_vehicle(&self, mut id: i32) -> i32 {
        for _ in 0..16 {
            match self.vehicles.get(&id) {
                Some(vehicle) if *vehicle != id => id = *vehicle,
                _ => break,
            }
        }
        id
    }

    pub fn colliders(&self, id: i32, pos: [f64; 3], reach: f64, out: &mut Vec<Collider>) {
        out.clear();
        let vehicle = self.root_vehicle(id);
        for (&other, entity) in &self.entries {
            if other == id || self.root_vehicle(other) == vehicle {
                continue;
            }
            let kind = entity.kind;
            let size = if kind.player_shape {
                player_size(entity.pose)
            } else {
                kind.size
            };
            let size = size.map(|n| n * entity.scale);
            let extent = reach + f64::from(size[0].max(size[1]));
            if pos
                .iter()
                .zip(entity.pos)
                .any(|(a, b)| (a - b).abs() > extent)
            {
                continue;
            }
            let bounds = bounds(entity.pos, size);
            let solid = match kind.collision {
                CollisionKind::Push => false,
                CollisionKind::Solid => true,
                CollisionKind::Platform => pos[1] >= bounds[4] - 1e-7,
            };
            out.push(Collider {
                bounds,
                pos: entity.pos,
                solid,
                push: kind.collision == CollisionKind::Push && !matches!(entity.pose, 2 | 7),
            });
        }
    }
}

fn read_position(c: &mut Cursor<&[u8]>) -> Result<[f64; 3]> {
    ensure!(c.remaining() >= 24, "truncated entity position");
    Ok(std::array::from_fn(|_| c.get_f64()))
}

fn read_count(c: &mut Cursor<&[u8]>, entry_bytes: usize) -> Result<usize> {
    let count = read_varint(c)? as usize;
    ensure!(
        count <= c.remaining() / entry_bytes,
        "invalid entity packet count"
    );
    Ok(count)
}

fn read_relative_position(
    c: &mut Cursor<&[u8]>,
    protocol: i32,
    mut pos: [f64; 3],
) -> Result<[f64; 3]> {
    let steps = if protocol >= 777 {
        (read_varint(c)? as u32 >> 1) as usize
    } else {
        0
    };
    ensure!(steps <= c.remaining() / 7, "truncated stepped movement");
    for _ in 0..steps.max(1) {
        if steps != 0 {
            read_varint(c)?;
        }
        ensure!(c.remaining() >= 6, "truncated relative entity movement");
        for axis in &mut pos {
            let delta = c.get_i16();
            if delta != 0 {
                *axis = ((*axis * 4096.0 + 0.5).floor() + f64::from(delta)) / 4096.0;
            }
        }
    }
    Ok(pos)
}

fn read_position_path(c: &mut Cursor<&[u8]>) -> Result<[f64; 3]> {
    match read_varint(c)? {
        0 => read_position(c),
        1 => {
            let count = read_count(c, 25)?;
            ensure!(count != 0, "empty entity position path");
            let mut end = [0.0; 3];
            for _ in 0..count {
                end = read_position(c)?;
                read_varint(c)?;
            }
            Ok(end)
        }
        _ => bail!("unknown entity position path"),
    }
}

fn read_metadata(c: &mut Cursor<&[u8]>) -> Result<Metadata> {
    let mut data = Metadata::default();
    while c.has_remaining() {
        let index = c.get_u8();
        if index > 8 {
            break;
        }
        let ty = read_varint(c)?;
        ensure!(c.has_remaining(), "truncated entity metadata entry");
        match (index, ty) {
            (0, 0) => data.flags = Some(c.get_u8()),
            (1, 1) => data.air = Some(read_varint(c)?),
            (7, 1) => {
                read_varint(c)?;
            }
            (8, 0) => data.living_flags = Some(c.get_u8()),
            (2, 6) => {
                if c.get_u8() != 0 {
                    nbt::read(c)?;
                }
            }
            (3 | 4, 8) => c.advance(1),
            (5, 8) => data.no_gravity = Some(c.get_u8() != 0),
            (6, 20) => data.pose = Some(read_varint(c)?),
            _ => break,
        }
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::write_varint;
    use bytes::{BufMut, BytesMut};

    #[test]
    fn tracked_boat_moves_and_disappears_on_both_protocols() {
        for protocol in [774, 777] {
            let t = pumbo_data::tables(ProtocolVersion(protocol)).unwrap();
            let boat = t.registry("entity_type").unwrap().id("oak_boat").unwrap();
            let mut entities = Entities::default();
            let mut p = BytesMut::new();
            write_varint(&mut p, 42);
            p.extend_from_slice(&[0; 16]);
            write_varint(&mut p, boat as i32);
            for n in [10.0, 2.0, 3.0] {
                p.put_f64(n);
            }
            entities.spawn(&mut Cursor::new(&p), protocol).unwrap();

            p.clear();
            write_varint(&mut p, 42);
            if protocol >= 777 {
                write_varint(&mut p, 4);
                write_varint(&mut p, 1);
                p.put_i16(512);
                p.put_i16(0);
                p.put_i16(128);
                write_varint(&mut p, 2);
                p.put_i16(512);
                p.put_i16(0);
                p.put_i16(-128);
            } else {
                p.put_i16(1024);
                p.put_i16(0);
                p.put_i16(0);
                p.put_u8(0);
            }
            entities
                .movement(&mut Cursor::new(&p), protocol, Movement::Relative)
                .unwrap();
            let mut nearby = Vec::new();
            entities.colliders(1, [10.0, 2.0, 3.0], 2.0, &mut nearby);
            assert_eq!(nearby.len(), 1);
            assert!(nearby[0].solid);
            assert_eq!(nearby[0].pos, [10.25, 2.0, 3.0]);

            p.clear();
            write_varint(&mut p, 42);
            if protocol >= 777 {
                write_varint(&mut p, 0);
            }
            for n in [12.0, 2.0, 3.0] {
                p.put_f64(n);
            }
            entities
                .movement(&mut Cursor::new(&p), protocol, Movement::Sync)
                .unwrap();
            assert_eq!(entities.entries[&42].pos, [12.0, 2.0, 3.0]);

            entities
                .set_passengers(&mut Cursor::new(&[42, 1, 1][..]))
                .unwrap();
            assert!(entities.riding(1));
            entities.colliders(1, [12.0, 2.0, 3.0], 2.0, &mut nearby);
            assert!(nearby.is_empty());

            entities.remove(&mut Cursor::new(&[1, 42][..])).unwrap();
            assert!(!entities.riding(1));
            assert!(!entities.tracks(42));
        }
    }

    #[test]
    fn entity_metadata_updates_glide_flag_pose_and_gravity() {
        let packet = [1, 0, 0, 0x80, 5, 8, 1, 6, 20, 1, 255];
        let data = Entities::default()
            .metadata(&mut Cursor::new(&packet[..]), 1)
            .unwrap()
            .unwrap();
        assert_eq!(data.flags, Some(0x80));
        assert_eq!(data.pose, Some(1));
        assert_eq!(data.no_gravity, Some(true));
    }
}
