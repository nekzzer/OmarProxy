
use anyhow::{anyhow, Result};
use pumbo_data::Tables;
use serde_json::Value as J;
use std::collections::HashMap;
use std::io::Read;

pub struct Legacy {
    pub states: Vec<i32>,
    pub blocks: Vec<i32>,
    pub items: HashMap<(i32, i32), i32>,
    pub items_back: HashMap<i32, (i32, i32)>,
    pub mobs: HashMap<i32, (String, i32)>,
    pub objects: HashMap<i32, (String, i32)>,
    pub effects: HashMap<i32, i32>,
    pub biomes: Vec<String>,
}

fn gunzip(b: &[u8]) -> Result<J> {
    let mut s = String::new();
    flate2::read::GzDecoder::new(b).read_to_string(&mut s)?;
    Ok(serde_json::from_str(&s)?)
}

pub fn release(protocol: i32) -> Option<&'static str> {
    Some(match protocol {
        4 | 5 => "1.7",
        47 => "1.8",
        107 | 108 => "1.9",
        109 => "1.9.2",
        110 => "1.9.4",
        210 => "1.10",
        315 => "1.11",
        316 => "1.11.2",
        335 => "1.12",
        338 => "1.12.1",
        340 => "1.12.2",
        _ => return None,
    })
}

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

fn state_of(t: &Tables, full: &str) -> Option<u32> {
    let (name, props) = match full.split_once('[') {
        Some((n, p)) => (n, p.trim_end_matches(']')),
        None => (full, ""),
    };
    let name = rename_block(short(name));
    let block = t.block(name)?;
    let pairs: Vec<(&str, &str)> = props
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .filter(|(k, _)| block.properties.iter().any(|p| p.name == *k))
        .collect();
    block.state_id(&pairs).or(Some(block.default_state()))
}

fn rename_block(name: &str) -> &str {
    match name {
        "grass" => "short_grass",
        "grass_path" => "dirt_path",
        "chain" => "iron_chain",
        "sign" => "oak_sign",
        "wall_sign" => "oak_wall_sign",
        other => other,
    }
}

fn rename_item(name: &str) -> &str {
    match name {
        "grass" => "short_grass",
        "grass_path" => "dirt_path",
        "scute" => "turtle_scute",
        "sign" => "oak_sign",
        "zombie_pigman_spawn_egg" => "zombified_piglin_spawn_egg",
        other => other,
    }
}

pub fn rename_entity(name: &str) -> String {
    let snake = {
        let mut out = String::new();
        for (i, c) in name.chars().enumerate() {
            if c.is_ascii_uppercase() {
                if i > 0 {
                    out.push('_');
                }
                out.push(c.to_ascii_lowercase());
            } else if c == ' ' {
                out.push('_');
            } else {
                out.push(c);
            }
        }
        out
    };
    let n = short(&snake);
    match n {
        "xp_orb" | "x_p_orb" => "experience_orb",
        "ender_crystal" => "end_crystal",
        "eye_of_ender_signal" => "eye_of_ender",
        "fireworks_rocket" | "fireworks_rocket_entity" => "firework_rocket",
        "evocation_fangs" => "evoker_fangs",
        "evocation_illager" => "evoker",
        "vindication_illager" => "vindicator",
        "illusion_illager" => "illusioner",
        "villager_golem" => "iron_golem",
        "snowman" | "snow_man" => "snow_golem",
        "zombie_pigman" | "pig_zombie" => "zombified_piglin",
        "lava_slime" => "magma_cube",
        "wither_boss" => "wither",
        "mushroom_cow" => "mooshroom",
        "ozelot" => "ocelot",
        "entity_horse" => "horse",
        "commandblock_minecart" | "minecart_command_block" => "command_block_minecart",
        "minecart_rideable" => "minecart",
        "minecart_chest" => "chest_minecart",
        "minecart_furnace" => "furnace_minecart",
        "minecart_t_n_t" | "minecart_tnt" => "tnt_minecart",
        "minecart_hopper" => "hopper_minecart",
        "minecart_spawner" | "minecart_mob_spawner" => "spawner_minecart",
        "primed_tnt" => "tnt",
        "falling_sand" => "falling_block",
        "thrown_egg" => "egg",
        "thrown_enderpearl" => "ender_pearl",
        "thrown_potion" | "potion" => "splash_potion",
        "thrown_exp_bottle" | "xp_bottle" => "experience_bottle",
        "fishing_hook" | "fishing__hook" => "fishing_bobber",
        "leash_knot" => "leash_knot",
        "boat" => "oak_boat",
        "giant" => "giant",
        "cave_spider" => "cave_spider",
        "polar_bear" => "polar_bear",
        other => other,
    }
    .to_owned()
}

pub fn rename_biome(name: &str) -> &str {
    match short(name) {
        "extreme_hills" => "mountains",
        "smaller_extreme_hills" => "mountain_edge",
        "extreme_hills_with_trees" => "wooded_mountains",
        "forest_hills" => "wooded_hills",
        "ice_flats" => "snowy_tundra",
        "ice_mountains" => "snowy_mountains",
        "mushroom_island" => "mushroom_fields",
        "mushroom_island_shore" => "mushroom_field_shore",
        "beaches" => "beach",
        "cold_beach" => "snowy_beach",
        "stone_beach" => "stone_shore",
        "roofed_forest" => "dark_forest",
        "taiga_cold" => "snowy_taiga",
        "taiga_cold_hills" => "snowy_taiga_hills",
        "redwood_taiga" => "giant_tree_taiga",
        "redwood_taiga_hills" => "giant_tree_taiga_hills",
        "savanna_rock" => "savanna_plateau",
        "mesa" => "badlands",
        "mesa_rock" => "wooded_badlands_plateau",
        "mesa_clear_rock" => "badlands_plateau",
        "sky" => "the_end",
        "hell" => "nether_wastes",
        "void" => "the_void",
        "frozen_ocean" => "frozen_ocean",
        other => other,
    }
}

pub fn build(protocol: i32, tb: &Tables) -> Result<Legacy> {
    let label = release(protocol).ok_or_else(|| anyhow!("No legacy data for {protocol}"))?;
    let legacy = gunzip(include_bytes!("../../assets/legacy/legacy.json.gz"))?;
    let versions = gunzip(include_bytes!("../../assets/legacy/versions.json.gz"))?;
    let data = &versions[label];
    let stone = tb.block("stone").map_or(1, |b| b.default_state() as i32);

    let mut states = vec![-1i32; 65536];
    if let Some(blocks) = legacy["blocks"].as_object() {
        for (key, name) in blocks {
            let Some((id, meta)) = key.split_once(':') else { continue };
            let (Ok(id), Ok(meta)) = (id.parse::<usize>(), meta.parse::<usize>()) else { continue };
            if id < 4096 && meta < 16 {
                if let Some(s) = name.as_str().and_then(|n| state_of(tb, n)) {
                    states[id << 4 | meta] = s as i32;
                }
            }
        }
    }
    for id in 0..4096usize {
        let base = states[id << 4];
        for meta in 0..16 {
            if states[id << 4 | meta] < 0 {
                states[id << 4 | meta] = if base >= 0 { base } else if id == 0 { 0 } else { stone };
            }
        }
    }

    let block_index: HashMap<&str, i32> =
        tb.blocks.iter().enumerate().map(|(i, b)| (short(&b.name), i as i32)).collect();
    let mut blocks = vec![0i32; 4096];
    if let Some(list) = data["blocks"].as_array() {
        for b in list {
            let (Some(id), Some(name)) = (b[0].as_u64(), b[1].as_str()) else { continue };
            let name = legacy["blocks"][format!("{id}:0")]
                .as_str()
                .map(|n| n.split('[').next().unwrap_or(n).to_owned())
                .unwrap_or_else(|| name.to_owned());
            if let Some(&i) = block_index.get(rename_block(short(&name))) {
                if (id as usize) < 4096 {
                    blocks[id as usize] = i;
                }
            }
        }
    }

    let item_ids: HashMap<String, i32> = tb
        .registry("item")
        .map(|r| r.entries.iter().enumerate().map(|(i, e)| (short(e).to_owned(), i as i32)).collect())
        .unwrap_or_default();
    let mut items = HashMap::new();
    let mut items_back = HashMap::new();
    if let Some(list) = legacy["items"].as_object() {
        for (key, name) in list {
            let Some((id, damage)) = key.split_once(':') else { continue };
            let (Ok(id), Ok(damage)) = (id.parse::<i32>(), damage.parse::<i32>()) else { continue };
            let Some(name) = name.as_str() else { continue };
            if let Some(&new) = item_ids.get(rename_item(short(name))) {
                items.insert((id, damage), new);
                items_back.entry(new).or_insert((id, damage));
            }
        }
    }

    let entity_ids: HashMap<String, i32> = tb
        .registry("entity_type")
        .map(|r| r.entries.iter().enumerate().map(|(i, e)| (short(e).to_owned(), i as i32)).collect())
        .unwrap_or_default();
    let mut mobs = HashMap::new();
    let mut objects = HashMap::new();
    if let Some(list) = data["entities"].as_array() {
        for e in list {
            let (Some(id), Some(name)) = (e[0].as_i64(), e[1].as_str()) else { continue };
            let new = rename_entity(name);
            let Some(&new_id) = entity_ids.get(&new) else { continue };
            if e[2].as_str() == Some("object") {
                objects.insert(id as i32, (new, new_id));
            } else {
                mobs.insert(id as i32, (new, new_id));
            }
        }
    }
    for (id, name) in [(1, "oak_boat"), (2, "item"), (10, "minecart"), (50, "tnt"), (60, "arrow"), (61, "snowball"),
        (62, "egg"), (63, "fireball"), (64, "small_fireball"), (65, "ender_pearl"), (66, "wither_skull"),
        (70, "falling_block"), (71, "item_frame"), (72, "eye_of_ender"), (73, "splash_potion"),
        (75, "experience_bottle"), (76, "firework_rocket"), (77, "leash_knot"), (78, "armor_stand"),
        (90, "fishing_bobber"), (91, "spectral_arrow"), (93, "dragon_fireball")]
    {
        if let Some(&new_id) = entity_ids.get(name) {
            objects.entry(id).or_insert((name.to_owned(), new_id));
        }
    }

    let effect_ids: HashMap<String, i32> = tb
        .registry("mob_effect")
        .map(|r| r.entries.iter().enumerate().map(|(i, e)| (short(e).to_owned(), i as i32)).collect())
        .unwrap_or_default();
    let mut effects = HashMap::new();
    if let Some(list) = data["effects"].as_array() {
        for e in list {
            let (Some(id), Some(name)) = (e[0].as_i64(), e[1].as_str()) else { continue };
            let snake = rename_entity(name);
            let name = match snake.as_str() {
                "jump" => "jump_boost",
                "confusion" => "nausea",
                "damage_boost" => "strength",
                "move_speed" => "speed",
                "move_slowdown" => "slowness",
                "dig_speed" => "haste",
                "dig_slowdown" => "mining_fatigue",
                "heal" => "instant_health",
                "harm" => "instant_damage",
                "fire_resistance" => "fire_resistance",
                other => other,
            };
            if let Some(&new) = effect_ids.get(name) {
                effects.insert(id as i32, new);
            }
        }
    }

    let mut biomes = Vec::new();
    if let Some(list) = data["biomes"].as_array() {
        for b in list {
            let (Some(id), Some(name)) = (b[0].as_u64(), b[1].as_str()) else { continue };
            let id = id as usize;
            if id < 256 {
                if biomes.len() <= id {
                    biomes.resize(id + 1, "plains".to_owned());
                }
                biomes[id] = rename_biome(&rename_entity(name)).to_owned();
            }
        }
    }

    Ok(Legacy { states, blocks, items, items_back, mobs, objects, effects, biomes })
}

#[cfg(test)]
mod tests {
    #[test]
    fn builds_1_12_2() {
        let tb = crate::translation::tables::get(774).unwrap();
        let l = super::build(340, tb).unwrap();
        let stone = tb.block("stone").unwrap().default_state() as i32;
        assert_eq!(l.states[1 << 4], stone);
        let granite = tb.block("granite").unwrap().default_state() as i32;
        assert_eq!(l.states[1 << 4 | 1], granite);
        assert!(l.items.contains_key(&(1, 0)));
        assert!(l.mobs.values().any(|(n, _)| n == "zombie"));
        assert!(l.objects.values().any(|(n, _)| n == "item"));
        assert!(l.biomes.iter().any(|b| b == "plains"));
        assert!(!l.effects.is_empty());
    }
}
