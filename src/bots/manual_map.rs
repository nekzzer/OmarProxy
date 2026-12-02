use crate::protocol::{self, nbt, packet, read_varint, write_varint};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use pumbo_protocol::{Direction, Phase, ProtocolVersion};
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const SIDE: usize = 128;
const PIXELS: usize = SIDE * SIDE;
const MAX_MAPS: usize = 64;
const MAX_INVENTORY_UPDATES: usize = 256;
const CLIENT_SET_CONTENT: i32 = 18;
const CLIENT_SET_SLOT: i32 = 20;
const CLIENT_SET_PLAYER_INVENTORY: i32 = 106;
const OFF_HAND: i16 = 45;

#[derive(Clone)]
struct MapRecord {
    bot: String,
    source_id: i32,
    pixels: std::sync::Arc<Vec<u8>>,
    updated: Instant,
}

#[derive(Default)]
struct Store {
    maps: HashMap<(String, String), Vec<MapRecord>>,
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(Mutex::default)
}

fn lock() -> std::sync::MutexGuard<'static, Store> {
    store().lock().unwrap_or_else(|e| e.into_inner())
}

impl Store {
    fn prune(&mut self) {
        self.maps.retain(|_, maps| {
            maps.retain(|m| m.updated.elapsed() < Duration::from_secs(15 * 60));
            !maps.is_empty()
        });
    }

    fn update(&mut self, owner: &str, server: &str, bot: &str, source_id: i32, patch: Patch) {
        self.prune();
        let maps = self.maps.entry((owner.into(), server.into())).or_default();
        let pixels = if let Some(record) = maps
            .iter_mut()
            .find(|m| m.bot == bot && m.source_id == source_id)
        {
            let mut pixels = (*record.pixels).clone();
            patch.apply(&mut pixels);
            record.pixels = std::sync::Arc::new(pixels.clone());
            record.updated = Instant::now();
            return;
        } else {
            let mut pixels = vec![0; PIXELS];
            patch.apply(&mut pixels);
            pixels
        };
        maps.push(MapRecord {
            bot: bot.into(),
            source_id,
            pixels: std::sync::Arc::new(pixels),
            updated: Instant::now(),
        });
        if maps.len() > MAX_MAPS {
            let oldest = maps
                .iter()
                .enumerate()
                .min_by_key(|(_, m)| m.updated)
                .map(|(i, _)| i)
                .unwrap_or(0);
            maps.remove(oldest);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Patch {
    columns: usize,
    rows: usize,
    x: usize,
    z: usize,
    colors: Vec<u8>,
}

impl Patch {
    fn apply(&self, pixels: &mut [u8]) {
        for row in 0..self.rows {
            let destination = (self.z + row) * SIDE + self.x;
            let source = row * self.columns;
            pixels[destination..destination + self.columns]
                .copy_from_slice(&self.colors[source..source + self.columns]);
        }
    }
}

fn decode_patch(payload: &[u8]) -> Result<(i32, Option<Patch>)> {
    let mut c = Cursor::new(payload);
    let map_id = read_varint(&mut c)?;
    ensure!(c.remaining() >= 3, "truncated map header");
    c.advance(2);
    if c.get_u8() != 0 {
        let icons = read_varint(&mut c)?;
        ensure!((0..=1024).contains(&icons), "invalid map icon count");
        for _ in 0..icons {
            read_varint(&mut c)?;
            ensure!(c.remaining() >= 4, "truncated map icon");
            c.advance(3);
            if c.get_u8() != 0 {
                nbt::read(&mut c)?;
            }
        }
    }
    ensure!(c.has_remaining(), "missing map patch");
    let columns = c.get_u8() as usize;
    if columns == 0 {
        ensure!(!c.has_remaining(), "trailing map data");
        return Ok((map_id, None));
    }
    ensure!(c.remaining() >= 3, "truncated map patch");
    let rows = c.get_u8() as usize;
    let x = c.get_u8() as usize;
    let z = c.get_u8() as usize;
    ensure!(
        rows > 0 && x + columns <= SIDE && z + rows <= SIDE,
        "invalid map patch"
    );
    let len = read_varint(&mut c)?;
    let expected = columns * rows;
    ensure!(
        len >= 0 && len as usize == expected && c.remaining() == expected,
        "invalid map pixels"
    );
    let colors = c.copy_to_bytes(expected).to_vec();
    Ok((
        map_id,
        Some(Patch {
            columns,
            rows,
            x,
            z,
            colors,
        }),
    ))
}

pub fn capture(owner: &str, server: &str, bot: &str, payload: &[u8]) -> Result<()> {
    let (source_id, patch) = decode_patch(payload)?;
    if let Some(patch) = patch {
        lock().update(owner, server, bot, source_id, patch);
    }
    Ok(())
}

fn latest(owner: &str, server: &str) -> Option<MapRecord> {
    let mut store = lock();
    store.prune();
    store
        .maps
        .get(&(owner.into(), server.into()))?
        .iter()
        .max_by_key(|m| m.updated)
        .cloned()
}

fn next(owner: &str, server: &str, selected: Option<i32>) -> Option<MapRecord> {
    let mut store = lock();
    store.prune();
    let maps = store.maps.get(&(owner.into(), server.into()))?;
    let mut maps: Vec<_> = maps.to_vec();
    maps.sort_by(|a, b| (a.source_id, &a.bot).cmp(&(b.source_id, &b.bot)));
    if let Some(selected) = selected {
        if let Some(index) = maps.iter().position(|m| m.source_id == selected) {
            return maps.get((index + 1) % maps.len()).cloned();
        }
    }
    maps.into_iter().max_by_key(|m| m.updated)
}

fn wall(owner: &str, server: &str) -> Option<MapRecord> {
    let mut store = lock();
    store.prune();
    let maps = store.maps.get(&(owner.into(), server.into()))?;
    let latest = maps.iter().max_by_key(|m| m.updated)?;
    let mut maps: Vec<_> = maps
        .iter()
        .filter(|m| {
            m.bot == latest.bot
                && latest.updated.duration_since(m.updated) <= Duration::from_secs(5)
        })
        .cloned()
        .collect();
    maps.sort_by_key(|m| m.source_id);
    if maps.len() == 1 {
        return maps.into_iter().next();
    }
    let count = maps.len();
    let columns = (count as f64).sqrt().ceil() as usize;
    let rows = count.div_ceil(columns);
    let cell_width = SIDE / columns;
    let cell_height = SIDE / rows;
    let mut pixels = vec![0; PIXELS];
    for (index, map) in maps.iter().enumerate() {
        let cell_x = index % columns;
        let cell_z = index / columns;
        for z in 0..cell_height {
            for x in 0..cell_width {
                let source_x = x * SIDE / cell_width;
                let source_z = z * SIDE / cell_height;
                let destination = (cell_z * cell_height + z) * SIDE + cell_x * cell_width + x;
                pixels[destination] = map.pixels[source_z * SIDE + source_x];
            }
        }
    }
    Some(MapRecord {
        bot: format!("{} (стена: {count} карт)", latest.bot),
        source_id: latest.source_id,
        pixels: std::sync::Arc::new(pixels),
        updated: latest.updated,
    })
}

fn packet_id(protocol: i32, name: &str) -> Result<i32> {
    pumbo_data::tables(ProtocolVersion(protocol))?
        .packet_id(Phase::Play, Direction::Clientbound, name)
        .ok_or_else(|| anyhow::anyhow!("no packet {name} in {protocol}"))
}

fn registry_id(protocol: i32, registry: &str, entry: &str) -> Result<i32> {
    let tables = pumbo_data::tables(ProtocolVersion(protocol))?;
    let registry = tables
        .registry(registry)
        .ok_or_else(|| anyhow::anyhow!("missing registry {registry}"))?;
    registry
        .id(entry)
        .map(|id| id as i32)
        .ok_or_else(|| anyhow::anyhow!("missing registry entry {entry}"))
}

fn map_packets(protocol: i32, map_id: i32, pixels: &[u8]) -> Result<Vec<BytesMut>> {
    ensure!(pixels.len() == PIXELS, "invalid map image size");
    let mut data = packet(packet_id(protocol, "map_item_data")?);
    write_varint(&mut data, map_id);
    data.put_i8(0);
    data.put_u8(1);
    data.put_u8(0);
    data.put_u8(SIDE as u8);
    data.put_u8(SIDE as u8);
    data.put_u8(0);
    data.put_u8(0);
    write_varint(&mut data, PIXELS as i32);
    data.extend_from_slice(pixels);

    let mut slot = packet(packet_id(protocol, "container_set_slot")?);
    slot.put_u8(0);
    write_varint(&mut slot, 0);
    slot.put_i16(OFF_HAND);
    write_varint(&mut slot, 1);
    write_varint(
        &mut slot,
        registry_id(protocol, "minecraft:item", "minecraft:filled_map")?,
    );
    write_varint(&mut slot, 1);
    write_varint(&mut slot, 0);
    write_varint(
        &mut slot,
        registry_id(
            protocol,
            "minecraft:data_component_type",
            "minecraft:map_id",
        )?,
    );
    write_varint(&mut slot, map_id);
    Ok(vec![data, slot])
}

pub struct Reply {
    pub packets: Vec<BytesMut>,
    pub message: String,
}

#[derive(Default)]
pub struct Viewer {
    active: bool,
    selected: Option<i32>,
    baseline: Option<BytesMut>,
    updates: std::collections::VecDeque<BytesMut>,
    next_id: i32,
    seen: Option<(i32, Instant)>,
}

impl Viewer {
    fn remember(&mut self, baseline: bool, p: &BytesMut) {
        if baseline {
            self.baseline = Some(p.clone());
            self.updates.clear();
        } else if self.updates.back() != Some(p) {
            if self.updates.len() >= MAX_INVENTORY_UPDATES {
                self.updates.pop_front();
            }
            self.updates.push_back(p.clone());
        }
    }

    pub fn observe_backend(&mut self, p: &BytesMut) -> bool {
        let Ok(pid) = protocol::id(p) else {
            return false;
        };
        if !matches!(
            pid,
            CLIENT_SET_CONTENT | CLIENT_SET_SLOT | CLIENT_SET_PLAYER_INVENTORY
        ) {
            return false;
        }
        let mut c = Cursor::new(p.as_ref());
        if read_varint(&mut c).is_err() {
            return false;
        }
        let baseline = pid == CLIENT_SET_CONTENT;
        if pid != CLIENT_SET_PLAYER_INVENTORY && (!c.has_remaining() || c.get_u8() != 0) {
            return false;
        }
        self.remember(baseline, p);
        self.active
    }

    fn show(&mut self, map: MapRecord) -> Result<Reply> {
        if self.next_id < 1_000_000 {
            self.next_id = 1_000_000;
        }
        self.next_id += 1;
        let packets = map_packets(774, self.next_id, &map.pixels)?;
        self.active = true;
        self.selected = Some(map.source_id);
        self.seen = Some((map.source_id, map.updated));
        Ok(Reply {
            packets,
            message: format!(
                "§aКарта от {}. §7/bots chat <код>: ответить, /bots map off: скрыть.",
                map.bot
            ),
        })
    }

    fn hide(&mut self) -> Vec<BytesMut> {
        let was_active = self.active;
        self.active = false;
        self.selected = None;
        if was_active {
            self.baseline
                .iter()
                .chain(self.updates.iter())
                .cloned()
                .collect()
        } else {
            Vec::new()
        }
    }

    pub fn auto_reply(&mut self, owner: &str, server: &str) -> Result<Option<Reply>> {
        if self.active {
            return Ok(None);
        }
        let Some(current) = latest(owner, server) else {
            return Ok(None);
        };
        if current.updated.elapsed() < Duration::from_millis(250)
            || self.seen == Some((current.source_id, current.updated))
        {
            return Ok(None);
        }
        let identity = (current.source_id, current.updated);
        let map = wall(owner, server).unwrap_or(current);
        let reply = self.show(map)?;
        self.seen = Some(identity);
        Ok(Some(reply))
    }

    pub fn after_command(&mut self, line: &str, answer: &str) -> Vec<BytesMut> {
        let mut args = line.split_whitespace();
        let is_answer = matches!(args.next(), Some("bots" | ".bots" | "/bots"))
            && args.next() == Some("chat")
            && answer.starts_with("§aВ очереди:");
        if is_answer {
            self.hide()
        } else {
            Vec::new()
        }
    }

    pub fn command(&mut self, line: &str, owner: &str, server: &str) -> Option<Result<Reply>> {
        let mut args = line.split_whitespace();
        if !matches!(args.next()?, "bots" | ".bots" | "/bots") || args.next()? != "map" {
            return None;
        }
        Some((|| match args.next() {
            None => {
                let map = latest(owner, server).ok_or_else(|| {
                    anyhow::anyhow!("Боты ещё не получили карту. Подожди обновления капчи.")
                })?;
                self.show(map)
            }
            Some("next") => {
                let map = next(owner, server, self.selected)
                    .ok_or_else(|| anyhow::anyhow!("Боты ещё не получили карту."))?;
                self.show(map)
            }
            Some("wall") => {
                let map = wall(owner, server)
                    .ok_or_else(|| anyhow::anyhow!("Для этого бота нет настенных карт."))?;
                self.show(map)
            }
            Some("off") => {
                if let Some(current) = latest(owner, server) {
                    self.seen = Some((current.source_id, current.updated));
                }
                let was_active = self.active;
                let packets = self.hide();
                Ok(Reply {
                    packets,
                    message: if was_active {
                        "§7Показ карты выключен, инвентарь восстановлен."
                    } else {
                        "§7Показ карты уже выключен."
                    }
                    .into(),
                })
            }
            _ => Ok(Reply {
                packets: Vec::new(),
                message: "§7/bots map [next|wall|off]".into(),
            }),
        })())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_patch(map_id: i32, color: u8) -> BytesMut {
        let mut p = BytesMut::new();
        write_varint(&mut p, map_id);
        p.put_i8(0);
        p.put_u8(1);
        p.put_u8(0);
        p.put_u8(128);
        p.put_u8(128);
        p.put_u8(0);
        p.put_u8(0);
        write_varint(&mut p, PIXELS as i32);
        p.extend_from_slice(&vec![color; PIXELS]);
        p
    }

    #[test]
    fn map_patch_decode_and_update() {
        let owner = uuid::Uuid::new_v4().to_string();
        let server = "test:25565";
        capture(&owner, server, "bot", &full_patch(7, 34)).unwrap();
        let map = latest(&owner, server).unwrap();
        assert_eq!(map.source_id, 7);
        assert!(map.pixels.iter().all(|p| *p == 34));
        let mut patch = BytesMut::new();
        write_varint(&mut patch, 7);
        patch.extend_from_slice(&[0, 1, 0, 1, 1, 2, 3]);
        write_varint(&mut patch, 1);
        patch.put_u8(99);
        capture(&owner, server, "bot", &patch).unwrap();
        assert_eq!(latest(&owner, server).unwrap().pixels[3 * SIDE + 2], 99);
        lock().maps.remove(&(owner, server.into()));
    }

    #[test]
    fn map_item_and_image_are_valid_for_both_protocols() {
        for protocol in [774, 777] {
            let packets = map_packets(protocol, 1_000_001, &vec![34; PIXELS]).unwrap();
            assert_eq!(
                protocol::id(&packets[0]).unwrap(),
                packet_id(protocol, "map_item_data").unwrap()
            );
            let mut c = Cursor::new(packets[0].as_ref());
            read_varint(&mut c).unwrap();
            let start = c.position() as usize;
            let module = pumbo_data::DataVersion::new(
                pumbo_data::tables(ProtocolVersion(protocol)).unwrap(),
            );
            let ctx = pumbo_protocol::packets::Ctx::new(&module, Direction::Clientbound);
            let decoded = pumbo_protocol::packets::decode::<
                pumbo_protocol::packets::world::MapItemData,
            >(&packets[0][start..], &ctx)
            .unwrap();
            assert_eq!(decoded.map_id, 1_000_001);
            assert_eq!(decoded.patch.unwrap().colors.len(), PIXELS);
            let mut c = Cursor::new(packets[1].as_ref());
            read_varint(&mut c).unwrap();
            let start = c.position() as usize;
            let slot = pumbo_protocol::packets::decode::<
                pumbo_protocol::packets::world::ContainerSetSlot,
            >(&packets[1][start..], &ctx)
            .unwrap();
            assert_eq!(slot.slot, OFF_HAND);
            assert_eq!(slot.item.count, 1);
            assert_eq!(
                protocol::id(&packets[1]).unwrap(),
                packet_id(protocol, "container_set_slot").unwrap()
            );
        }
    }

    #[test]
    fn wall_is_combined_and_next_cycles() {
        let owner = uuid::Uuid::new_v4().to_string();
        let server = "test:25565";
        capture(&owner, server, "bot", &full_patch(2, 20)).unwrap();
        capture(&owner, server, "bot", &full_patch(1, 10)).unwrap();
        let map = wall(&owner, server).unwrap();
        assert_eq!(map.pixels[0], 10);
        assert_eq!(map.pixels[64], 20);
        let current = next(&owner, server, Some(2)).unwrap();
        assert_eq!(current.source_id, 1);
        lock().maps.remove(&(owner, server.into()));
    }

    #[test]
    fn automatic_view_appears_once_and_closes_after_answer() {
        let owner = uuid::Uuid::new_v4().to_string();
        let server = "test:25565";
        capture(&owner, server, "bot", &full_patch(9, 34)).unwrap();
        {
            let mut store = lock();
            for map in store.maps.get_mut(&(owner.clone(), server.into())).unwrap() {
                map.updated = Instant::now() - Duration::from_secs(1);
            }
        }
        let mut viewer = Viewer::default();
        assert_eq!(
            viewer
                .auto_reply(&owner, server)
                .unwrap()
                .unwrap()
                .packets
                .len(),
            2
        );
        assert!(viewer.auto_reply(&owner, server).unwrap().is_none());
        viewer.after_command("/bots chat 1234", "§aВ очереди: 1.");
        assert!(!viewer.active);
        assert!(viewer.auto_reply(&owner, server).unwrap().is_none());
        lock().maps.remove(&(owner, server.into()));
    }

    #[test]
    fn viewer_hides_and_restores_inventory() {
        let owner = uuid::Uuid::new_v4().to_string();
        let server = "test:25565";
        capture(&owner, server, "bot", &full_patch(1, 34)).unwrap();
        let mut viewer = Viewer::default();
        let mut update = packet(CLIENT_SET_SLOT);
        update.put_u8(0);
        write_varint(&mut update, 0);
        update.put_i16(OFF_HAND);
        write_varint(&mut update, 0);
        assert!(!viewer.observe_backend(&update));
        let reply = viewer.command("bots map", &owner, server).unwrap().unwrap();
        assert_eq!(reply.packets.len(), 2);
        assert!(viewer.observe_backend(&update));
        let reply = viewer
            .command("bots map off", &owner, server)
            .unwrap()
            .unwrap();
        assert_eq!(reply.packets, vec![update]);
        lock().maps.remove(&(owner, server.into()));
    }
}
