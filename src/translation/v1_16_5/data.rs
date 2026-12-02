
use super::io::R;
use crate::protocol::{nbt, packet, write_string, write_varint};
use anyhow::{anyhow, Result};
use bytes::BytesMut;
use pumbo_protocol::ProtocolVersion;
use std::{collections::HashMap, sync::OnceLock};

pub const NONE: u16 = 0xffff;
pub const LIVING: u8 = 1;
pub const MOB: u8 = 2;
pub const PLAYER: u8 = 4;
pub const ARMOR_STAND: u8 = 8;
pub const ITEM: u8 = 16;
pub const ITEM_FRAME: u8 = 32;
pub const FALLING_BLOCK: u8 = 64;

pub struct Data {
    pub block_state: Vec<u16>,
    pub block: Vec<u16>,
    pub item: Vec<u16>,
    pub item_reverse: Vec<u16>,
    pub entity_type: Vec<u16>,
    pub sound: Vec<u16>,
    pub menu: Vec<u16>,
    pub mob_effect: Vec<u16>,
    pub entity_class: Vec<u8>,
    registries: HashMap<String, HashMap<String, i32>>,
    item_names: Vec<String>,
    pub air_states: [u32; 3],
    pub state_bits: u32,
    pub biome_names: Vec<String>,
    pub biome_bits: u32,
    pub configuration: Vec<BytesMut>,
    pub dimension_types: Vec<String>,
}

fn ceil_log2(n: u32) -> u32 {
    32 - (n.max(1) - 1).leading_zeros()
}

pub fn get() -> Result<&'static Data> {
    static DATA: OnceLock<Data> = OnceLock::new();
    if let Some(d) = DATA.get() {
        return Ok(d);
    }
    let d = load()?;
    Ok(DATA.get_or_init(|| d))
}

fn tables() -> Result<HashMap<String, Vec<u16>>> {
    let mut b = R::new(include_bytes!("../../../assets/v1_16_5/mappings.bin"));
    let mut out = HashMap::new();
    while b.remaining() > 0 {
        let n = b.u8()? as usize;
        let name = String::from_utf8(b.take(n)?.to_vec())?;
        let count = u32::from_le_bytes(b.take(4)?.try_into()?) as usize;
        let raw = b.take(count * 2)?;
        out.insert(
            name,
            raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect(),
        );
    }
    Ok(out)
}

fn load() -> Result<Data> {
    let mut t = tables()?;
    let mut take = |n: &str| t.remove(n).ok_or_else(|| anyhow!("Missing table {n}"));
    let block_state = take("block_state")?;
    let block = take("block")?;
    let item = take("item")?;
    let item_reverse = take("item_reverse")?;
    let entity_type = take("entity_type")?;
    let sound = take("sound")?;
    let menu = take("menu")?;
    let mob_effect = take("mob_effect")?;
    let entity_class = take("entity_class")?.into_iter().map(|c| c as u8).collect();

    let pumbo = pumbo_data::tables(ProtocolVersion(774))?;
    let short = |s: &str| pumbo_data::short_name(s).to_string();
    let registries: HashMap<_, _> = pumbo
        .registries
        .iter()
        .map(|r| {
            (
                short(&r.name),
                r.entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| (short(e), i as i32))
                    .collect::<HashMap<_, _>>(),
            )
        })
        .collect();
    let item_names = pumbo
        .registries
        .iter()
        .find(|r| short(&r.name) == "item")
        .map(|r| r.entries.iter().map(|e| short(e)).collect())
        .unwrap_or_default();
    let air = |n: &str| pumbo.block(n).map(|b| b.default_state()).unwrap_or(0);
    let air_states = [air("air"), air("cave_air"), air("void_air")];
    let states = pumbo.block_state_count();

    let (configuration, biome_names, dimension_types) = configuration()?;
    Ok(Data {
        block_state,
        block,
        item,
        item_reverse,
        entity_type,
        sound,
        menu,
        mob_effect,
        entity_class,
        registries,
        item_names,
        air_states,
        state_bits: ceil_log2(states),
        biome_bits: ceil_log2(biome_names.len() as u32),
        biome_names,
        configuration,
        dimension_types,
    })
}

impl Data {
    pub fn id(&self, registry: &str, name: &str) -> Option<i32> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.registries.get(registry)?.get(name).copied()
    }
    pub fn state(&self, old: i32) -> i32 {
        self.block_state
            .get(old as usize)
            .filter(|&&s| s != NONE)
            .map_or(0, |&s| i32::from(s))
    }
    pub fn item(&self, old: i32) -> i32 {
        self.item.get(old as usize).filter(|&&s| s != NONE).map_or(1, |&s| i32::from(s))
    }
    pub fn item_back(&self, new: i32) -> i32 {
        self.item_reverse.get(new as usize).map_or(1, |&s| i32::from(s))
    }
    pub fn item_name(&self, new: i32) -> &str {
        self.item_names.get(new as usize).map_or("stone", String::as_str)
    }
    pub fn entity(&self, old: i32) -> Option<i32> {
        self.entity_type
            .get(old as usize)
            .filter(|&&s| s != NONE)
            .map(|&s| i32::from(s))
    }
    pub fn class(&self, new_type: i32) -> u8 {
        self.entity_class.get(new_type as usize).copied().unwrap_or(0)
    }
    pub fn sound(&self, old: i32) -> Option<i32> {
        self.sound.get(old as usize).filter(|&&s| s != NONE).map(|&s| i32::from(s))
    }
    pub fn is_air(&self, state: u32) -> bool {
        self.air_states.contains(&state)
    }
    pub fn biome(&self, name: &str) -> i32 {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let name = biome_rename(name);
        self.biome_names
            .iter()
            .position(|b| b == name)
            .or_else(|| self.biome_names.iter().position(|b| b == "plains"))
            .unwrap_or(0) as i32
    }
    pub fn dimension_type(&self, effects: &str) -> i32 {
        let effects = effects.strip_prefix("minecraft:").unwrap_or(effects);
        self.dimension_types
            .iter()
            .position(|d| d == effects)
            .unwrap_or(0) as i32
    }
}

pub fn biome_rename(name: &str) -> &str {
    match name {
        "mountains" | "mountain_edge" => "windswept_hills",
        "gravelly_mountains" | "modified_gravelly_mountains" => "windswept_gravelly_hills",
        "wooded_mountains" => "windswept_forest",
        "tall_birch_forest" | "tall_birch_hills" => "old_growth_birch_forest",
        "giant_tree_taiga" | "giant_tree_taiga_hills" => "old_growth_pine_taiga",
        "giant_spruce_taiga" | "giant_spruce_taiga_hills" => "old_growth_spruce_taiga",
        "snowy_tundra" | "snowy_mountains" => "snowy_plains",
        "jungle_edge" | "modified_jungle_edge" => "sparse_jungle",
        "modified_jungle" | "jungle_hills" => "jungle",
        "bamboo_jungle_hills" => "bamboo_jungle",
        "stone_shore" => "stony_shore",
        "shattered_savanna" | "shattered_savanna_plateau" => "windswept_savanna",
        "wooded_badlands_plateau" | "modified_wooded_badlands_plateau" => "wooded_badlands",
        "badlands_plateau" | "modified_badlands_plateau" => "badlands",
        "dark_forest_hills" => "dark_forest",
        "birch_forest_hills" => "birch_forest",
        "wooded_hills" => "forest",
        "taiga_hills" | "taiga_mountains" => "taiga",
        "snowy_taiga_hills" | "snowy_taiga_mountains" => "snowy_taiga",
        "swamp_hills" => "swamp",
        "desert_hills" | "desert_lakes" => "desert",
        "mushroom_field_shore" => "mushroom_fields",
        "deep_warm_ocean" => "warm_ocean",
        other => other,
    }
}

fn set(compound: &mut Vec<(Vec<u8>, nbt::Tag)>, key: &str, value: nbt::Tag) {
    if let Some(slot) = compound.iter_mut().find(|(k, _)| k == key.as_bytes()) {
        slot.1 = value;
    } else {
        compound.push((key.as_bytes().to_vec(), value));
    }
}

fn configuration() -> Result<(Vec<BytesMut>, Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    let mut flags = packet(0x0c);
    write_varint(&mut flags, 1);
    write_string(&mut flags, "minecraft:vanilla");
    out.push(flags);
    let mut biomes = Vec::new();
    let mut dimensions = Vec::new();
    let mut r = R::new(include_bytes!("../../../assets/registries-1.21.11.bin"));
    while r.remaining() > 0 {
        let n = r.len(1 << 22)?;
        let frame = r.take(n)?;
        let mut p = R::new(frame);
        let id = p.varint()?;
        let name = p.string(256)?;
        if name != "minecraft:worldgen/biome" && name != "minecraft:dimension_type" {
            out.push(BytesMut::from(frame));
            continue;
        }
        let count = p.len(4096)?;
        let mut b = packet(id);
        write_string(&mut b, &name);
        write_varint(&mut b, count as i32);
        for _ in 0..count {
            let entry = p.string(256)?;
            let short = entry.strip_prefix("minecraft:").unwrap_or(&entry).to_owned();
            write_string(&mut b, &entry);
            let has = p.bool()?;
            io_bool(&mut b, has);
            if has {
                let mut c = std::io::Cursor::new(&frame[frame.len() - p.remaining()..]);
                let tag = nbt::read(&mut c)?;
                p.take(c.position() as usize)?;
                let mut tag = tag.ok_or_else(|| anyhow!("Empty registry entry"))?;
                if name == "minecraft:dimension_type" {
                    if let nbt::Tag::Compound(fields) = &mut tag {
                        let logical = fields
                            .iter()
                            .find(|(k, _)| k == b"logical_height")
                            .and_then(|(_, v)| match v {
                                nbt::Tag::Int(i) => Some(*i),
                                _ => None,
                            })
                            .unwrap_or(256);
                        set(fields, "min_y", nbt::Tag::Int(0));
                        set(fields, "height", nbt::Tag::Int(256));
                        set(fields, "logical_height", nbt::Tag::Int(logical.min(256)));
                    }
                }
                nbt::write(&mut b, &tag);
            }
            if name == "minecraft:dimension_type" {
                dimensions.push(short);
            } else {
                biomes.push(short);
            }
        }
        out.push(b);
    }
    out.push(BytesMut::from(&include_bytes!("../../../assets/tags-1.21.11.bin")[..]));
    out.push(packet(3));
    Ok((out, biomes, dimensions))
}

fn io_bool(b: &mut BytesMut, v: bool) {
    super::io::bool(b, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_load() {
        let d = get().unwrap();
        assert_eq!(d.block_state.len(), 17112);
        assert_eq!(d.state(1), 1);
        assert!(d.biome_names.iter().any(|b| b == "plains"));
        assert_eq!(d.dimension_types.len(), 4);
        assert_eq!(d.biome("mountains"), d.biome("windswept_hills"));
        assert_eq!(d.id("command_argument_type", "brigadier:string"), Some(5));
        assert_eq!(d.state_bits, 15);
    }
}
