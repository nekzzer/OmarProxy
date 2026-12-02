
use crate::protocol::{nbt::Tag, packet, write_string, write_varint};
use crate::translation::schema::{Schema, V};
use crate::translation::v1_16_5::{io::R, text};
use anyhow::{anyhow, Result};
use bytes::{BufMut, BytesMut};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const PROTOCOL: i32 = 769;

pub fn supports(protocol: i32) -> bool {
    schema_text(protocol).is_some()
}

fn schema_text(protocol: i32) -> Option<(&'static str, &'static str)> {
    Some(match protocol {
        755 => (
            include_str!("../../../assets/protocol/1.17.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        756 => (
            include_str!("../../../assets/protocol/1.17.1.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        757 => (
            include_str!("../../../assets/protocol/1.18.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        758 => (
            include_str!("../../../assets/protocol/1.18.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        107 => (
            include_str!("../../../assets/protocol/1.9.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        108 => (
            include_str!("../../../assets/protocol/1.9.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        109 => (
            include_str!("../../../assets/protocol/1.9.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        110 => (
            include_str!("../../../assets/protocol/1.9.4.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        210 => (
            include_str!("../../../assets/protocol/1.10.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        315 => (
            include_str!("../../../assets/protocol/1.11.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        316 => (
            include_str!("../../../assets/protocol/1.11.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        4 | 5 => (
            include_str!("../../../assets/protocol/1.7.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        47 => (
            include_str!("../../../assets/protocol/1.8.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        335 => (
            include_str!("../../../assets/protocol/1.12.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        338 => (
            include_str!("../../../assets/protocol/1.12.1.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        340 => (
            include_str!("../../../assets/protocol/1.12.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        393 => (
            include_str!("../../../assets/protocol/1.13.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        401 => (
            include_str!("../../../assets/protocol/1.13.1.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        404 => (
            include_str!("../../../assets/protocol/1.13.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        477 => (
            include_str!("../../../assets/protocol/1.14.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        480 => (
            include_str!("../../../assets/protocol/1.14.1.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        485 => (
            include_str!("../../../assets/protocol/1.14.3.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        490 => (
            include_str!("../../../assets/protocol/1.14.3.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        498 => (
            include_str!("../../../assets/protocol/1.14.4.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        573 => (
            include_str!("../../../assets/protocol/1.15.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        575 => (
            include_str!("../../../assets/protocol/1.15.1.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        578 => (
            include_str!("../../../assets/protocol/1.15.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        735 => (
            include_str!("../../../assets/protocol/1.16.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        736 => (
            include_str!("../../../assets/protocol/1.16.1.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        759 => (
            include_str!("../../../assets/protocol/1.19.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        760 => (
            include_str!("../../../assets/protocol/1.19.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        761 => (
            include_str!("../../../assets/protocol/1.19.3.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        762 => (
            include_str!("../../../assets/protocol/1.19.4.json"),
            include_str!("../../../assets/protocol/entities-1.19.4.json"),
        ),
        763 => (
            include_str!("../../../assets/protocol/1.20.json"),
            include_str!("../../../assets/protocol/entities-1.20.json"),
        ),
        775 | 776 => (
            include_str!("../../../assets/protocol/26.1.json"),
            include_str!("../../../assets/protocol/entities-26.1.json"),
        ),
        764 => (
            include_str!("../../../assets/protocol/1.20.2.json"),
            include_str!("../../../assets/protocol/entities-1.20.2.json"),
        ),
        765 => (
            include_str!("../../../assets/protocol/1.20.3.json"),
            include_str!("../../../assets/protocol/entities-1.20.3.json"),
        ),
        766 => (
            include_str!("../../../assets/protocol/1.20.5.json"),
            include_str!("../../../assets/protocol/entities-1.20.5.json"),
        ),
        767 => (
            include_str!("../../../assets/protocol/1.21.1.json"),
            include_str!("../../../assets/protocol/entities-1.21.3.json"),
        ),
        768 => (
            include_str!("../../../assets/protocol/1.21.3.json"),
            include_str!("../../../assets/protocol/entities-1.21.3.json"),
        ),
        769 => (
            include_str!("../../../assets/protocol/1.21.4.json"),
            include_str!("../../../assets/protocol/entities-1.21.4.json"),
        ),
        770 => (
            include_str!("../../../assets/protocol/1.21.5.json"),
            include_str!("../../../assets/protocol/entities-1.21.5.json"),
        ),
        771 => (
            include_str!("../../../assets/protocol/1.21.6.json"),
            include_str!("../../../assets/protocol/entities-1.21.6.json"),
        ),
        772 => (
            include_str!("../../../assets/protocol/1.21.8.json"),
            include_str!("../../../assets/protocol/entities-1.21.8.json"),
        ),
        773 => (
            include_str!("../../../assets/protocol/1.21.9.json"),
            include_str!("../../../assets/protocol/entities-1.21.9.json"),
        ),
        _ => return None,
    })
}

const C: &str = "toClient";
const S: &str = "toServer";

pub struct Maps {
    v: i32,
    same_components: HashSet<String>,
    raw: HashSet<&'static str>,
    raw_back: HashSet<(String, String)>,
    a: Schema,
    b: Schema,
    a_tables: &'static pumbo_data::Tables,
    b_tables: &'static pumbo_data::Tables,
    states: Vec<i32>,
    statics: HashMap<&'static str, Vec<i32>>,
    statics_back: HashMap<&'static str, Vec<i32>>,
    entity_names_a: Vec<String>,
    entity_names_b: Vec<String>,
    meta_a: HashMap<String, Vec<String>>,
    meta_b: HashMap<String, Vec<String>>,
    names: HashMap<String, Vec<String>>,
    heights: HashMap<String, i32>,
    configuration: Vec<BytesMut>,
    air: [i32; 3],
    state_bits: u32,
    state_bits_a: u32,
    legacy: Option<crate::translation::legacy_ids::Legacy>,
}

fn short(s: &str) -> String {
    s.strip_prefix("minecraft:").unwrap_or(s).to_owned()
}

fn rename(registry: &str, name: &str) -> String {
    match (registry, name) {
        ("block" | "item", "chain") => "iron_chain".into(),
        ("entity_type", "potion") => "splash_potion".into(),
        _ => name.into(),
    }
}

fn ceil_log2(n: usize) -> u32 {
    usize::BITS - (n.max(1) - 1).leading_zeros()
}

const STATIC: [&str; 12] = [
    "item",
    "entity_type",
    "sound_event",
    "block_entity_type",
    "menu",
    "mob_effect",
    "potion",
    "block",
    "particle_type",
    "attribute",
    "villager_type",
    "villager_profession",
];

pub fn maps(v: i32) -> Result<&'static Maps> {
    static M: OnceLock<std::sync::Mutex<HashMap<i32, &'static Maps>>> = OnceLock::new();
    let cache = M.get_or_init(Default::default);
    if let Some(m) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&v) {
        return Ok(m);
    }
    let m: &'static Maps = Box::leak(Box::new(build(v)?));
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(v, m);
    Ok(m)
}

const RAW: [&str; 53] = [
    "keep_alive", "ping", "rel_entity_move", "entity_move_look", "entity_look",
    "entity_head_rotation", "entity_teleport", "sync_entity_position", "entity_status",
    "update_view_position", "update_view_distance", "simulation_distance", "update_time",
    "unload_chunk", "update_light", "game_state_change", "abilities", "experience",
    "update_health", "held_item_slot", "set_passengers", "attach_entity", "camera",
    "collect", "world_border_center", "world_border_lerp_size", "world_border_size",
    "world_border_warning_delay", "world_border_warning_reach", "initialize_world_border",
    "chunk_batch_start", "chunk_batch_finished", "block_break_animation", "set_ticking_state",
    "step_tick", "close_window", "craft_progress_bar", "open_book", "vehicle_move",
    "hurt_animation", "animation", "set_title_time", "clear_titles", "player_remove",
    "reset_score", "scoreboard_display_objective", "set_projectile_power", "face_player",
    "remove_resource_pack", "store_cookie", "transfer", "acknowledge_player_digging",
    "bundle_delimiter",
];

fn resolved(root: &serde_json::Value, local: &serde_json::Value, t: &serde_json::Value, seen: &mut Vec<String>) -> serde_json::Value {
    use serde_json::Value as J;
    match t {
        J::String(name) => {
            let def = local.get(name).or_else(|| root["types"].get(name));
            match def {
                Some(d) if d != "native" && !seen.contains(name) => {
                    seen.push(name.clone());
                    let r = resolved(root, local, d, seen);
                    seen.pop();
                    r
                }
                _ => t.clone(),
            }
        }
        J::Array(a) => J::Array(a.iter().map(|x| resolved(root, local, x, seen)).collect()),
        J::Object(o) => J::Object(o.iter().map(|(k, x)| (k.clone(), resolved(root, local, x, seen))).collect()),
        other => other.clone(),
    }
}

fn same_layout(a: &serde_json::Value, b: &serde_json::Value, state: &str, dir: &str, t: &serde_json::Value, u: &serde_json::Value) -> bool {
    resolved(a, &a[state][dir]["types"], t, &mut Vec::new()) == resolved(b, &b[state][dir]["types"], u, &mut Vec::new())
}

fn build(v: i32) -> Result<Maps> {
    let (schema, entities) = schema_text(v).ok_or_else(|| anyhow!("No schema for protocol {v}"))?;
    let b_text = include_str!("../../../assets/protocol/1.21.11.json");
    let mut ja: serde_json::Value = serde_json::from_str(schema)?;
    if v >= 766 {
        if let Ok(t) = crate::translation::tables::get(v) {
            let order = |name: &str| -> Option<serde_json::Value> {
                let r = t.registries.iter().find(|r| short(&r.name) == name)?;
                Some(serde_json::Value::Object(
                    r.entries.iter().enumerate().map(|(i, e)| (i.to_string(), serde_json::Value::String(short(e)))).collect(),
                ))
            };
            if let Some(m) = order("data_component_type") {
                if ja["types"]["SlotComponentType"][1]["mappings"].is_object() {
                    ja["types"]["SlotComponentType"][1]["mappings"] = m;
                }
            }
            if let Some(m) = order("particle_type") {
                if ja["types"]["Particle"][1][0]["type"][1]["mappings"].is_object() {
                    ja["types"]["Particle"][1][0]["type"][1]["mappings"] = m;
                }
            }
        }
    }
    let a = Schema::load(&ja.to_string())?;
    let b = Schema::load(b_text)?;
    let jb: serde_json::Value = serde_json::from_str(b_text)?;
    let mut same_components = HashSet::new();
    let comps = |j: &serde_json::Value| j["types"]["SlotComponent"][1][1]["type"][1]["fields"].as_object().cloned().unwrap_or_default();
    let (ca, cb) = (comps(&ja), comps(&jb));
    for (name, t) in &ca {
        if let Some(u) = cb.get(name) {
            if same_layout(&ja, &jb, "play", C, t, u) {
                same_components.insert(name.clone());
            }
        }
    }
    let mut raw = HashSet::new();
    for name in RAW {
        let t = serde_json::Value::String(format!("packet_{name}"));
        let has = |j: &serde_json::Value| j["play"][C]["types"].get(format!("packet_{name}")).is_some();
        if name == "bundle_delimiter" || (has(&ja) && has(&jb) && same_layout(&ja, &jb, "play", C, &t, &t)) {
            raw.insert(name);
        }
    }
    let mut raw_back = HashSet::new();
    for state in ["configuration", "play"] {
        if let Some(types) = jb[state][S]["types"].as_object() {
            for key in types.keys().filter(|k| k.starts_with("packet_")) {
                let t = serde_json::Value::String(key.clone());
                if ja[state][S]["types"].get(key).is_some() && same_layout(&ja, &jb, state, S, &t, &t) {
                    raw_back.insert((state.to_owned(), key["packet_".len()..].to_owned()));
                }
            }
        }
    }
    let tb = crate::translation::tables::get(774)?;
    let legacy = if v < 393 { Some(crate::translation::legacy_ids::build(v, tb)?) } else { None };
    let ta = if legacy.is_some() { tb } else { crate::translation::tables::get(v)? };
    let reg = |t: &'static pumbo_data::Tables, name: &str| -> Vec<String> {
        t.registries
            .iter()
            .find(|r| short(&r.name) == name)
            .map(|r| r.entries.iter().map(|e| short(e)).collect())
            .unwrap_or_default()
    };
    let mut statics = HashMap::new();
    let mut statics_back = HashMap::new();
    for name in STATIC {
        let (ea, eb) = if name == "block" {
            (
                ta.blocks.iter().map(|b| short(&b.name)).collect::<Vec<_>>(),
                tb.blocks.iter().map(|b| short(&b.name)).collect::<Vec<_>>(),
            )
        } else {
            (reg(ta, name), reg(tb, name))
        };
        let index: HashMap<&str, i32> = eb.iter().enumerate().map(|(i, n)| (n.as_str(), i as i32)).collect();
        let forward: Vec<i32> = ea
            .iter()
            .map(|n| index.get(rename(name, n).as_str()).copied().unwrap_or(-1))
            .collect();
        let mut back = vec![-1; eb.len()];
        for (old, &new) in forward.iter().enumerate() {
            if new >= 0 && back[new as usize] < 0 {
                back[new as usize] = old as i32;
            }
        }
        statics.insert(name, forward);
        statics_back.insert(name, back);
    }
    let mut states = Vec::new();
    for block in &ta.blocks {
        let name = rename("block", &short(&block.name));
        let target = tb.block(&name);
        for offset in 0..block.state_count() {
            let state = target.and_then(|t| {
                let values = block.state_values(offset)?;
                let props: Vec<(&str, &str)> = block
                    .properties
                    .iter()
                    .zip(values)
                    .filter(|(p, _)| t.properties.iter().any(|q| q.name == p.name))
                    .map(|(p, v)| (p.name.as_str(), v))
                    .collect();
                t.state_id(&props).or(Some(t.default_state()))
            });
            states.push(state.map_or(1, |s| s as i32));
        }
    }
    if let Some(l) = &legacy {
        states = l.states.clone();
        statics.insert("block", l.blocks.clone());
        let mut effects = vec![-1; 64];
        for (&old, &new) in &l.effects {
            if let Some(slot) = effects.get_mut(old as usize) {
                *slot = new;
            }
        }
        statics.insert("mob_effect", effects);
    }
    let air = |n: &str| tb.block(n).map_or(0, |b| b.default_state() as i32);
    let meta = |text: &str| -> Result<HashMap<String, Vec<String>>> {
        let v: serde_json::Value = serde_json::from_str(text)?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                Some((
                    e["name"].as_str()?.to_owned(),
                    e["metadataKeys"]
                        .as_array()?
                        .iter()
                        .filter_map(|k| k.as_str().map(str::to_owned))
                        .collect(),
                ))
            })
            .collect())
    };
    let (configuration, names, heights) = configuration(&b)?;
    Ok(Maps {
        v,
        same_components,
        raw,
        raw_back,
        states,
        statics,
        statics_back,
        entity_names_a: reg(ta, "entity_type"),
        entity_names_b: reg(tb, "entity_type"),
        meta_a: meta(entities)?,
        meta_b: meta(include_str!("../../../assets/protocol/entities-1.21.11.json"))?,
        names,
        heights,
        configuration,
        air: [air("air"), air("cave_air"), air("void_air")],
        state_bits: ceil_log2(tb.block_state_count() as usize),
        state_bits_a: if legacy.is_some() { 13 } else { ceil_log2(ta.block_state_count() as usize) },
        legacy,
        a,
        b,
        a_tables: ta,
        b_tables: tb,
    })
}

type Config = (Vec<BytesMut>, HashMap<String, Vec<String>>, HashMap<String, i32>);

fn configuration(b: &Schema) -> Result<Config> {
    let ctx = b.reader("configuration", C);
    let mut out = Vec::new();
    let mut flags = packet(0x0c);
    write_varint(&mut flags, 1);
    write_string(&mut flags, "minecraft:vanilla");
    out.push(flags);
    let mut names = HashMap::new();
    let mut heights = HashMap::new();
    let mut r = R::new(include_bytes!("../../../assets/registries-1.21.11.bin"));
    while r.remaining() > 0 {
        let n = r.len(1 << 22)?;
        let frame = r.take(n)?;
        let mut p = R::new(frame);
        p.varint()?;
        let v = ctx.read_packet("registry_data", p.rest(), &mut |_, _| {})?;
        let id = short(v.get("id").and_then(V::str).unwrap_or_default());
        let mut list = Vec::new();
        if let Some(V::Arr(entries)) = v.get("entries") {
            for e in entries {
                let key = short(e.get("key").and_then(V::str).unwrap_or_default());
                if id == "dimension_type" {
                    if let Some(V::Opt(Some(nbt))) = e.get("value") {
                        if let V::Nbt(Some(Tag::Compound(f))) = nbt.as_ref() {
                            if let Some((_, Tag::Int(h))) = f.iter().find(|(k, _)| k == b"height") {
                                heights.insert(key.clone(), *h);
                            }
                        }
                    }
                }
                list.push(key);
            }
        }
        names.insert(id, list);
        out.push(BytesMut::from(frame));
    }
    out.push(BytesMut::from(&include_bytes!("../../../assets/tags-1.21.11.bin")[..]));
    out.push(packet(3));
    Ok((out, names, heights))
}

impl Maps {
    fn map(&self, registry: &str, old: i64) -> Option<i64> {
        self.statics
            .get(registry)?
            .get(usize::try_from(old).ok()?)
            .filter(|&&v| v >= 0)
            .map(|&v| i64::from(v))
    }
    fn back(&self, registry: &str, new: i64) -> Option<i64> {
        self.statics_back
            .get(registry)?
            .get(usize::try_from(new).ok()?)
            .filter(|&&v| v >= 0)
            .map(|&v| i64::from(v))
    }
    fn state(&self, old: i64) -> i64 {
        usize::try_from(old)
            .ok()
            .and_then(|i| self.states.get(i))
            .map_or(1, |&s| i64::from(s))
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Config,
    Play,
}

#[derive(Default)]
pub struct Output {
    pub client: Vec<BytesMut>,
    pub server: Vec<BytesMut>,
    pub deferred: Vec<BytesMut>,
}

pub struct Translation {
    m: &'static Maps,
    server: Phase,
    client: Phase,
    dynamic: HashMap<String, Vec<String>>,
    entities: HashMap<i64, String>,
    world: String,
    sections: usize,
    chat_index: i64,
    sneaking: bool,
    player_id: i64,
    legacy: bool,
    held: Vec<BytesMut>,
    held_server: Vec<BytesMut>,
    logged: bool,
    synth: Vec<BytesMut>,
    dim_names: Vec<String>,
    heights: HashMap<String, i32>,
    server_dims: Vec<(String, i32, i32)>,
    dim_elements: Vec<(String, Tag)>,
    skylight: bool,
    after: Vec<(String, V)>,
    pending_meta: Option<(i64, V)>,
    tab: HashSet<String>,
}

pub fn fix_text(tag: &mut Tag) {
    match tag {
        Tag::Compound(fields) => {
            for (_, v) in fields.iter_mut() {
                fix_text(v);
            }
            let take = |fields: &mut Vec<(Vec<u8>, Tag)>, key: &[u8]| {
                let i = fields.iter().position(|(k, _)| k == key)?;
                Some(fields.remove(i).1)
            };
            if let Some(Tag::Compound(click)) = take(fields, b"clickEvent") {
                let get = |k: &[u8]| click.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                if let (Some(Tag::String(action)), Some(Tag::String(value))) = (get(b"action"), get(b"value")) {
                    let key: &[u8] = match action.as_slice() {
                        b"open_url" => b"url",
                        b"run_command" | b"suggest_command" => b"command",
                        b"change_page" => b"page",
                        _ => b"value",
                    };
                    let value = if key == b"page" {
                        Tag::Int(String::from_utf8_lossy(&value).trim().parse().unwrap_or(1))
                    } else {
                        Tag::String(value)
                    };
                    fields.push((
                        b"click_event".to_vec(),
                        Tag::Compound(vec![(b"action".to_vec(), Tag::String(action)), (key.to_vec(), value)]),
                    ));
                }
            }
            if let Some(Tag::Compound(hover)) = take(fields, b"hoverEvent") {
                let get = |k: &[u8]| hover.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                if let Some(Tag::String(action)) = get(b"action") {
                    if action == b"show_text" {
                        if let Some(contents) = get(b"contents").or_else(|| get(b"value")) {
                            fields.push((
                                b"hover_event".to_vec(),
                                Tag::Compound(vec![
                                    (b"action".to_vec(), Tag::String(action)),
                                    (b"value".to_vec(), contents),
                                ]),
                            ));
                        }
                    }
                }
            }
        }
        Tag::List(_, items) => items.iter_mut().for_each(fix_text),
        _ => {}
    }
}

fn fix_block_entity(tag: &mut Tag) {
    if let Tag::Compound(fields) = tag {
        for (k, v) in fields.iter_mut() {
            if k == b"front_text" || k == b"back_text" {
                if let Tag::Compound(side) = v {
                    for (sk, sv) in side.iter_mut() {
                        if sk == b"messages" || sk == b"filtered_messages" {
                            if let Tag::List(_, lines) = sv {
                                let converted: Vec<Tag> = lines
                                    .iter()
                                    .map(|l| match l {
                                        Tag::String(s) => match text::json(&text::from_mutf8(s)) {
                                            Tag::String(t) => Tag::Compound(vec![(b"text".to_vec(), Tag::String(t))]),
                                            t => t,
                                        },
                                        t => t.clone(),
                                    })
                                    .collect();
                                *sv = Tag::List(10, converted);
                            }
                        }
                    }
                }
            }
        }
    }
    fix_text(tag);
}

fn walk_nbt(v: &mut V) {
    match v {
        V::Nbt(Some(t)) => fix_text(t),
        V::Arr(a) => a.iter_mut().for_each(walk_nbt),
        V::Opt(Some(x)) => walk_nbt(x),
        V::Obj(f) => f.iter_mut().for_each(|(_, x)| walk_nbt(x)),
        _ => {}
    }
}

fn vec3(v: &mut V, key: &str, scale: f64) {
    if let Some(x) = v.get_mut(key) {
        if !matches!(x.get("x"), Some(V::Int(_))) {
            return;
        }
        let f = |k: &str| x.get(k).and_then(V::int).unwrap_or(0) as f64 / scale;
        *x = V::Obj(vec![
            ("x".into(), V::F64(f("x"))),
            ("y".into(), V::F64(f("y"))),
            ("z".into(), V::F64(f("z"))),
        ]);
    }
}

pub fn codec_dimensions(codec: &Tag) -> Vec<(String, i32, i32)> {
    let Some(reg) = nbt_get(codec, "minecraft:dimension_type") else { return Vec::new() };
    let Some(Tag::List(_, entries)) = nbt_get(reg, "value") else { return Vec::new() };
    entries
        .iter()
        .filter_map(|e| {
            let name = match nbt_get(e, "name")? {
                Tag::String(s) => text::from_mutf8(s),
                _ => return None,
            };
            let element = nbt_get(e, "element")?;
            let int = |k: &str| match nbt_get(element, k) {
                Some(Tag::Int(i)) => Some(*i),
                _ => None,
            };
            Some((name, int("min_y").unwrap_or(0), int("height").unwrap_or(256)))
        })
        .collect()
}

fn codec_elements(codec: &Tag) -> Vec<(String, Tag)> {
    let Some(reg) = nbt_get(codec, "minecraft:dimension_type") else { return Vec::new() };
    let Some(Tag::List(_, entries)) = nbt_get(reg, "value") else { return Vec::new() };
    entries
        .iter()
        .filter_map(|e| match (nbt_get(e, "name")?, nbt_get(e, "element")?) {
            (Tag::String(n), el) => Some((text::from_mutf8(n), el.clone())),
            _ => None,
        })
        .collect()
}

pub fn codec_names(codec: &Tag) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    let Tag::Compound(registries) = codec else { return out };
    for (key, reg) in registries {
        let Some(Tag::List(_, entries)) = nbt_get(reg, "value") else { continue };
        let mut names: Vec<(i32, String)> = entries
            .iter()
            .filter_map(|e| {
                let name = match nbt_get(e, "name")? {
                    Tag::String(s) => text::from_mutf8(s),
                    _ => return None,
                };
                let id = match nbt_get(e, "id")? {
                    Tag::Int(i) => *i,
                    _ => return None,
                };
                Some((id, short(&name)))
            })
            .collect();
        names.sort();
        let mut list = Vec::new();
        for (id, name) in names {
            let id = id.max(0) as usize;
            if id < 4096 {
                if list.len() <= id {
                    list.resize(id + 1, String::new());
                }
                list[id] = name;
            }
        }
        out.insert(short(&String::from_utf8_lossy(key)), list);
    }
    out
}

fn old_metadata_type(v: i32, n: i64) -> Option<&'static str> {
    const BEFORE_1_19_3: [&str; 19] = [
        "byte", "int", "float", "string", "component", "optional_component", "item_stack", "boolean",
        "rotations", "block_pos", "optional_block_pos", "direction", "optional_uuid",
        "optional_block_state", "compound_tag", "particle", "villager_data", "optional_unsigned_int", "pose",
    ];
    const FROM_1_19_3: [&str; 20] = [
        "byte", "int", "long", "float", "string", "component", "optional_component", "item_stack",
        "boolean", "rotations", "block_pos", "optional_block_pos", "direction", "optional_uuid",
        "optional_block_state", "compound_tag", "particle", "villager_data", "optional_unsigned_int", "pose",
    ];
    const BEFORE_1_13: [&str; 14] = [
        "byte", "int", "float", "string", "component", "item_stack", "boolean", "rotations", "block_pos",
        "optional_block_pos", "direction", "optional_uuid", "optional_block_state", "compound_tag",
    ];
    let table: &[&str] = if v >= 761 {
        &FROM_1_19_3
    } else if v >= 393 {
        &BEFORE_1_19_3
    } else {
        &BEFORE_1_13
    };
    table.get(usize::try_from(n).ok()?).copied()
}

fn legacy_block_entity(id: &str) -> &'static str {
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "Chest" | "chest" => "chest",
        "Sign" | "sign" => "sign",
        "MobSpawner" | "mob_spawner" => "mob_spawner",
        "Skull" | "skull" => "skull",
        "Banner" | "banner" => "banner",
        "Furnace" | "furnace" => "furnace",
        "Hopper" | "hopper" => "hopper",
        "EnchantTable" | "enchanting_table" => "enchanting_table",
        "Beacon" | "beacon" => "beacon",
        "EnderChest" | "ender_chest" => "ender_chest",
        "Trap" | "dispenser" => "dispenser",
        "Dropper" | "dropper" => "dropper",
        "RecordPlayer" | "jukebox" => "jukebox",
        "Piston" | "piston" => "piston",
        "Comparator" | "comparator" => "comparator",
        "Airportal" | "end_portal" => "end_portal",
        "EndGateway" | "end_gateway" => "end_gateway",
        "Control" | "command_block" => "command_block",
        "Structure" | "structure_block" => "structure_block",
        "DLDetector" | "daylight_detector" => "daylight_detector",
        "Cauldron" | "brewing_stand" => "brewing_stand",
        "shulker_box" => "shulker_box",
        "bed" => "bed",
        _ => "",
    }
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).take(1 << 24).read_to_end(&mut out).ok()?;
    Some(out)
}

fn as_compound(t: Tag) -> Tag {
    match t {
        Tag::String(s) => Tag::Compound(vec![(b"text".to_vec(), Tag::String(s))]),
        t => t,
    }
}

fn component(kind: &str, data: V) -> V {
    V::Obj(vec![("type".into(), V::Str(kind.into())), ("data".into(), data)])
}

fn nbt_get<'a>(t: &'a Tag, key: &str) -> Option<&'a Tag> {
    match t {
        Tag::Compound(f) => f.iter().find(|(k, _)| k == key.as_bytes()).map(|(_, v)| v),
        _ => None,
    }
}

fn nbt_text(t: &Tag) -> Option<Tag> {
    match t {
        Tag::String(s) => Some(text::json(&text::from_mutf8(s))),
        Tag::Compound(_) => {
            let mut t = t.clone();
            fix_text(&mut t);
            Some(t)
        }
        _ => None,
    }
}

fn nbt_components(tag: &Tag) -> Vec<V> {
    let mut out = Vec::new();
    let display = nbt_get(tag, "display");
    if let Some(name) = display.and_then(|d| nbt_get(d, "Name")).and_then(nbt_text) {
        out.push(component("custom_name", V::Nbt(Some(name))));
    }
    if let Some(Tag::List(_, lines)) = display.and_then(|d| nbt_get(d, "Lore")) {
        let lines: Vec<V> = lines.iter().filter_map(nbt_text).take(256).map(|l| V::Nbt(Some(l))).collect();
        out.push(component("lore", V::Arr(lines)));
    }
    if let Some(Tag::Int(color)) = display.and_then(|d| nbt_get(d, "color")) {
        out.push(component("dyed_color", V::Int(i64::from(*color))));
    }
    if ["Enchantments", "StoredEnchantments", "ench"]
        .iter()
        .any(|k| matches!(nbt_get(tag, k), Some(Tag::List(_, l)) if !l.is_empty()))
    {
        out.push(component("enchantment_glint_override", V::Bool(true)));
    }
    if let Some(Tag::Int(d)) = nbt_get(tag, "Damage") {
        if *d > 0 {
            out.push(component("damage", V::Int(i64::from(*d))));
        }
    }
    if let Some(Tag::Compound(owner)) = nbt_get(tag, "SkullOwner") {
        let owner = Tag::Compound(owner.clone());
        let name = match nbt_get(&owner, "Name") {
            Some(Tag::String(s)) => V::Opt(Some(Box::new(V::Str(text::from_mutf8(s))))),
            _ => V::Opt(None),
        };
        let uuid = match nbt_get(&owner, "Id") {
            Some(Tag::Ints(i)) if i.len() == 4 => {
                let mut u = [0u8; 16];
                for (k, x) in i.iter().enumerate() {
                    u[k * 4..k * 4 + 4].copy_from_slice(&x.to_be_bytes());
                }
                V::Opt(Some(Box::new(V::Uuid(u))))
            }
            _ => V::Opt(None),
        };
        let mut properties = Vec::new();
        if let Some(Tag::Compound(props)) = nbt_get(&owner, "Properties") {
            for (pname, values) in props {
                if let Tag::List(_, values) = values {
                    for value in values {
                        let s = |k: &str| match nbt_get(value, k) {
                            Some(Tag::String(x)) => Some(text::from_mutf8(x)),
                            _ => None,
                        };
                        if let Some(val) = s("Value") {
                            properties.push(V::Obj(vec![
                                ("name".into(), V::Str(String::from_utf8_lossy(pname).into_owned())),
                                ("value".into(), V::Str(val)),
                                ("signature".into(), V::Opt(s("Signature").map(|x| Box::new(V::Str(x))))),
                            ]));
                        }
                    }
                }
            }
        }
        let none = || V::Opt(None);
        out.push(component(
            "profile",
            V::Obj(vec![
                ("type".into(), V::Str("partial".into())),
                ("name".into(), name),
                ("uuid".into(), uuid),
                ("properties".into(), V::Arr(properties)),
                (
                    "skinPatch".into(),
                    V::Obj(vec![("body".into(), none()), ("cape".into(), none()), ("elytra".into(), none()), ("model".into(), none())]),
                ),
            ]),
        ));
    }
    out.push(component("custom_data", V::Nbt(Some(tag.clone()))));
    out
}

fn empty_slot() -> V {
    V::Obj(vec![("itemCount".into(), V::Int(0))])
}

impl Translation {
    pub fn new(v: i32) -> Result<Self> {
        let m = maps(v)?;
        Ok(Self {
            m,
            server: if v < 764 { Phase::Play } else { Phase::Config },
            client: Phase::Config,
            dynamic: HashMap::new(),
            entities: HashMap::new(),
            world: "minecraft:overworld".into(),
            sections: 24,
            chat_index: 0,
            sneaking: false,
            player_id: 0,
            legacy: v < 764,
            held: Vec::new(),
            held_server: Vec::new(),
            logged: false,
            synth: Vec::new(),
            dim_names: m.names.get("dimension_type").cloned().unwrap_or_default(),
            heights: m.heights.clone(),
            server_dims: Vec::new(),
            dim_elements: Vec::new(),
            skylight: true,
            after: Vec::new(),
            pending_meta: None,
            tab: HashSet::new(),
        })
    }

    fn dynamic_id(&self, registry: &str, old: i64) -> Option<i64> {
        let name = self.dynamic.get(registry)?.get(usize::try_from(old).ok()?)?;
        self.m
            .names
            .get(registry)?
            .iter()
            .position(|n| n == name)
            .map(|i| i as i64)
    }

    fn hook(&self, name: &str, v: &mut V) {
        let m = self.m;
        match name {
            "slot" | "Slot" if v.get("present").is_some() => {
                *v = self.legacy_slot(v);
            }
            "slot" if v.get("blockId").is_some() => {
                *v = self.legacy_item(v);
            }
            "Slot" => {
                if let Some(id) = v.get("itemId").and_then(V::int) {
                    match m.map("item", id) {
                        Some(new) => v.set("itemId", V::Int(new)),
                        None => {
                            *v = empty_slot();
                            return;
                        }
                    }
                }
                let mut hidden: Vec<String> = Vec::new();
                let mut hide_all = false;
                if let Some(V::Arr(components)) = v.get_mut("components") {
                    let mut out = Vec::new();
                    for mut c in components.drain(..) {
                        let kind = c.get("type").and_then(V::str).unwrap_or_default().to_owned();
                        if kind == "hide_tooltip" {
                            hide_all = true;
                            continue;
                        }
                        if self.component(&kind, &mut c, &mut hidden) {
                            out.push(c);
                        }
                    }
                    if hide_all || !hidden.is_empty() {
                        let ids: Vec<V> = hidden.iter().map(|n| V::Str(n.clone())).collect();
                        out.push(V::Obj(vec![
                            ("type".into(), V::Str("tooltip_display".into())),
                            (
                                "data".into(),
                                V::Obj(vec![
                                    ("hideTooltip".into(), V::Bool(hide_all)),
                                    ("hiddenComponents".into(), V::Arr(ids)),
                                ]),
                            ),
                        ]));
                    }
                    *components = out;
                }
                if let Some(V::Arr(removed)) = v.get_mut("removeComponents") {
                    removed.retain(|r| {
                        let t = r.get("type").and_then(V::str).unwrap_or_default();
                        m.same_components.contains(t)
                    });
                }
            }
            "Particle" => {
                if let Some(data) = v.get_mut("data") {
                    if let Some(s) = data.get("blockState").and_then(V::int) {
                        data.set("blockState", V::Int(m.state(s)));
                    }
                }
            }
            "ItemSoundHolder" => {
                if let Some(id) = v.get("soundId").and_then(V::int) {
                    v.set("soundId", V::Int(m.map("sound_event", id).unwrap_or(0)));
                }
            }
            "chunkBlockEntity" => {
                if let Some(t) = v.get("type").and_then(V::int) {
                    v.set("type", V::Int(m.map("block_entity_type", t).unwrap_or(0)));
                }
                if self.m.v < 770 {
                    if let Some(V::Nbt(Some(t))) = v.get_mut("nbtData") {
                        fix_block_entity(t);
                    }
                }
            }
            _ => {}
        }
    }

    fn legacy_slot(&self, v: &V) -> V {
        let m = self.m;
        if !matches!(v.get("present"), Some(V::Bool(true))) {
            return empty_slot();
        }
        let count = v.get("itemCount").and_then(V::int).unwrap_or(1);
        let Some(id) = v.get("itemId").and_then(V::int).and_then(|i| m.map("item", i)) else {
            return empty_slot();
        };
        let tag = match v.get("nbtData") {
            Some(V::Nbt(Some(t))) => Some(t.clone()),
            _ => None,
        };
        V::Obj(vec![
            ("itemCount".into(), V::Int(count.max(1))),
            ("itemId".into(), V::Int(id)),
            ("components".into(), V::Arr(tag.as_ref().map(nbt_components).unwrap_or_default())),
            ("removeComponents".into(), V::Arr(Vec::new())),
        ])
    }

    fn component(&self, kind: &str, c: &mut V, hidden: &mut Vec<String>) -> bool {
        let m = self.m;
        let show = |c: &V, key: &str| !matches!(c.get("data").and_then(|d| d.get(key)), Some(V::Bool(false)));
        match kind {
            "unbreakable" => {
                if matches!(c.get("data"), Some(V::Bool(false))) {
                    hidden.push(kind.into());
                }
                c.set("data", V::Void);
                true
            }
            "enchantments" | "stored_enchantments" => {
                if !show(c, "showTooltip") {
                    hidden.push(kind.into());
                }
                if let Some(V::Arr(list)) = c.get_mut("data").and_then(|d| d.get_mut("enchantments")) {
                    let mut out = Vec::new();
                    for mut e in list.drain(..) {
                        let id = e.get("id").and_then(V::int).unwrap_or(-1);
                        if let Some(new) = self.dynamic_id("enchantment", id) {
                            e.set("id", V::Int(new));
                            out.push(e);
                        }
                    }
                    *list = out;
                }
                true
            }
            "dyed_color" => {
                if !show(c, "showTooltip") {
                    hidden.push(kind.into());
                }
                let color = c.get("data").and_then(|d| d.get("color")).and_then(V::int).unwrap_or(0);
                c.set("data", V::Int(color));
                true
            }
            "profile" => {
                if let Some(d) = c.get_mut("data") {
                    let mut profile = vec![("type".to_owned(), V::Str("partial".into()))];
                    if let V::Obj(f) = std::mem::replace(d, V::Void) {
                        profile.extend(f);
                    }
                    let none = || V::Opt(None);
                    profile.push((
                        "skinPatch".into(),
                        V::Obj(vec![
                            ("body".into(), none()),
                            ("cape".into(), none()),
                            ("elytra".into(), none()),
                            ("model".into(), none()),
                        ]),
                    ));
                    *d = V::Obj(profile);
                }
                true
            }
            "tool" => {
                if let Some(V::Arr(rules)) = c.get_mut("data").and_then(|d| d.get_mut("rules")) {
                    for rule in rules.iter_mut() {
                        if let Some(V::Arr(ids)) = rule.get_mut("blocks").and_then(|b| b.get_mut("ids")) {
                            for id in ids.iter_mut() {
                                if let Some(old) = id.int() {
                                    *id = V::Int(m.map("block", old).unwrap_or(0));
                                }
                            }
                        }
                    }
                }
                if let Some(d) = c.get_mut("data") {
                    d.set("canDestroyBlocksInCreative", V::Bool(true));
                }
                true
            }
            "potion_contents" | "suspicious_stew_effects" => {
                if let Some(d) = c.get_mut("data") {
                    if let Some(V::Opt(Some(p))) = d.get_mut("potionId") {
                        if let Some(old) = p.int() {
                            **p = V::Int(m.map("potion", old).unwrap_or(0));
                        }
                    }
                    let list = match d {
                        V::Arr(_) => Some(d),
                        _ => d.get_mut("customEffects"),
                    };
                    if let Some(V::Arr(effects)) = list {
                        for e in effects.iter_mut() {
                            for key in ["id", "effect"] {
                                if let Some(old) = e.get(key).and_then(V::int) {
                                    e.set(key, V::Int(m.map("mob_effect", old).unwrap_or(0)));
                                }
                            }
                        }
                    }
                }
                true
            }
            "pot_decorations" => {
                if let Some(V::Arr(items)) = c.get_mut("data") {
                    for i in items.iter_mut() {
                        if let Some(old) = i.int() {
                            *i = V::Int(m.map("item", old).unwrap_or(0));
                        }
                    }
                }
                true
            }
            "repairable" => {
                if let Some(V::Arr(ids)) = c.get_mut("data").and_then(|d| d.get_mut("ids")) {
                    for i in ids.iter_mut() {
                        if let Some(old) = i.int() {
                            *i = V::Int(m.map("item", old).unwrap_or(0));
                        }
                    }
                }
                true
            }
            k => m.same_components.contains(k),
        }
    }

    pub fn translate(&mut self, p: &[u8], from_server: bool) -> Result<Output> {
        let mut r = R::new(p);
        let id = r.varint()?;
        let body = r.rest();
        static TRACE: OnceLock<bool> = OnceLock::new();
        if *TRACE.get_or_init(|| std::env::var_os("OMAR_TRACE_PACKETS").is_some()) {
            let (state, dir, schema) = if from_server {
                (if self.server == Phase::Config { "configuration" } else { "play" }, C, &self.m.a)
            } else {
                (if self.client == Phase::Config { "configuration" } else { "play" }, S, &self.m.b)
            };
            tracing::info!(target: "trace", dir, state, id, name = schema.name(state, dir, id).unwrap_or("?"), len = body.len(), "pkt");
        }
        let mut out = Output::default();
        if from_server {
            self.clientbound(id, body, &mut out)?;
            if self.legacy && self.client == Phase::Config {
                self.held.extend(std::mem::take(&mut out.client));
                out.client = std::mem::take(&mut self.synth);
            }
        } else if self.legacy && self.client == Phase::Config {
            self.legacy_configuration(id, body, &mut out);
        } else {
            self.serverbound(id, body, &mut out)?;
        }
        if self.legacy && !self.logged && !out.server.is_empty() {
            self.held_server.extend(std::mem::take(&mut out.server));
        }
        Ok(out)
    }

    fn dimension_by_element(&self, element: &Tag) -> String {
        if let Some((name, _)) = self.dim_elements.iter().find(|(_, e)| e == element) {
            return short(name);
        }
        let effects = match nbt_get(element, "effects") {
            Some(Tag::String(s)) => short(&text::from_mutf8(s)),
            _ => "overworld".into(),
        };
        self.dim_elements
            .iter()
            .map(|(n, _)| short(n))
            .find(|n| *n == effects)
            .unwrap_or(effects)
    }

    fn write_after(&self, extra: Vec<(String, V)>, out: &mut Output) {
        let m = self.m;
        for (name, v) in extra {
            let Some(id) = m.b.id("play", C, &name) else { continue };
            match m.b.reader("play", C).write_packet(&name, id, &v) {
                Ok(b) => out.client.push(b),
                Err(e) => tracing::warn!(packet = %name, "converted packet dropped: {e:#}"),
            }
        }
    }

    fn transform_legacy(&mut self, name: &str, v: &mut V) -> Option<Option<String>> {
        let m = self.m;
        let l = m.legacy.as_ref()?;
        if m.v < 47 {
            if let Some(target) = self.transform_17(name, v) {
                return Some(target);
            }
        }
        if m.v < 107 {
            if matches!(name, "spawn_entity" | "spawn_entity_living" | "named_entity_spawn" | "spawn_entity_experience_orb" | "entity_teleport") {
                for k in ["x", "y", "z"] {
                    if let Some(V::Int(i)) = v.get(k).cloned() {
                        v.set(k, V::F64(i as f64 / 32.0));
                    }
                }
                if v.get("objectUUID").is_none() && v.get("entityUUID").is_none() && v.get("playerUUID").is_none() {
                    let eid = v.get("entityId").and_then(V::int).unwrap_or(0);
                    let mut u = md5::compute(format!("omarproxy-entity-{eid}")).0;
                    u[6] = (u[6] & 0x0f) | 0x30;
                    u[8] = (u[8] & 0x3f) | 0x80;
                    let key = if name == "spawn_entity_living" { "entityUUID" } else { "objectUUID" };
                    v.set(key, V::Uuid(u));
                }
            }
            if matches!(name, "rel_entity_move" | "entity_move_look") {
                for k in ["dX", "dY", "dZ"] {
                    if let Some(i) = v.get(k).and_then(V::int) {
                        v.set(k, V::Int(i * 128));
                    }
                }
            }
            if name == "map_chunk_bulk" {
                self.chunk_bulk_18(v);
                return Some(None);
            }
            if name == "map_chunk" {
                let x = v.get("x").and_then(V::int).unwrap_or(0);
                let z = v.get("z").and_then(V::int).unwrap_or(0);
                let mask = v.get("bitMap").and_then(V::int).unwrap_or(0) as u16;
                let full = !matches!(v.get("groundUp"), Some(V::Bool(false)));
                if let (true, Some(V::Bytes(data))) = (full, v.get("chunkData").cloned()) {
                    let mut r = R::new(&data);
                    let skylight = self.skylight;
                    if let Some(c) = self.chunk_18(x, z, mask, skylight, &mut r) {
                        self.after.push(("map_chunk".into(), c));
                    }
                }
                return Some(None);
            }
        }
        let velocity = |v: &mut V| {
            if v.get("velocity").is_none() {
                v.set("velocity", V::Obj(vec![("x".into(), V::Int(0)), ("y".into(), V::Int(0)), ("z".into(), V::Int(0))]));
            }
            vec3(v, "velocity", 8000.0);
        };
        Some(match name {
            "spawn_entity" => {
                let eid = v.get("entityId").and_then(V::int)?;
                let kind = v.get("type").and_then(V::int).unwrap_or(0) as i32;
                let Some((type_name, new)) = l.objects.get(&kind).cloned() else { return Some(None) };
                let mut data = v.get("objectData").and_then(V::int).unwrap_or(0);
                if type_name == "falling_block" {
                    let legacy = ((data & 0xfff) << 4) | ((data >> 12) & 15);
                    data = m.state(legacy);
                }
                v.set("type", V::Int(i64::from(new)));
                v.set("objectData", V::Int(data));
                let yaw = v.get("yaw").cloned().unwrap_or(V::Int(0));
                v.set("headPitch", yaw);
                velocity(v);
                self.entities.insert(eid, type_name);
                Some("spawn_entity".into())
            }
            "entity_equipment" if v.get("item").is_some() => {
                let slot = v.get("slot").and_then(V::int).unwrap_or(0);
                let slot = if m.v < 107 { [0, 2, 3, 4, 5].get(slot as usize).copied().unwrap_or(0) } else { slot };
                let item = v.remove("item").unwrap_or_else(empty_slot);
                v.set("equipments", V::Arr(vec![V::Obj(vec![("slot".into(), V::Int(slot)), ("item".into(), item)])]));
                Some("entity_equipment".into())
            }
            "spawn_entity_living" => {
                let eid = v.get("entityId").and_then(V::int)?;
                let kind = v.get("type").and_then(V::int).unwrap_or(0) as i32;
                let Some((type_name, new)) = l.mobs.get(&kind).cloned() else { return Some(None) };
                let uuid = v.remove("entityUUID").unwrap_or(V::Uuid([0; 16]));
                v.set("objectUUID", uuid);
                v.set("type", V::Int(i64::from(new)));
                v.set("objectData", V::Int(0));
                velocity(v);
                self.entities.insert(eid, type_name);
                Some("spawn_entity".into())
            }
            "multi_block_change" if v.get("chunkX").is_some() => {
                let cx = v.get("chunkX").and_then(V::int).unwrap_or(0);
                let cz = v.get("chunkZ").and_then(V::int).unwrap_or(0);
                if let Some(V::Arr(records)) = v.get("records") {
                    for r in records {
                        let h = r.get("horizontalPos").and_then(V::int).unwrap_or(0);
                        let y = r.get("y").and_then(V::int).unwrap_or(0);
                        let block = r.get("blockId").and_then(V::int).unwrap_or(0);
                        let location = V::Obj(vec![
                            ("x".into(), V::Int(cx * 16 + (h >> 4))),
                            ("z".into(), V::Int(cz * 16 + (h & 15))),
                            ("y".into(), V::Int(y)),
                        ]);
                        self.after.push((
                            "block_change".into(),
                            V::Obj(vec![("location".into(), location), ("type".into(), V::Int(m.state(block)))]),
                        ));
                    }
                }
                None
            }
            "open_window" if matches!(v.get("inventoryType"), Some(V::Str(_))) => {
                let kind = short(v.get("inventoryType").and_then(V::str).unwrap_or_default());
                let slots = v.get("slotCount").and_then(V::int).unwrap_or(27);
                let menu = match kind.as_str() {
                    "chest" | "container" => format!("generic_9x{}", (slots / 9).clamp(1, 6)),
                    "crafting_table" => "crafting".into(),
                    "dispenser" | "dropper" => "generic_3x3".into(),
                    "enchanting_table" => "enchantment".into(),
                    "villager" => "merchant".into(),
                    "furnace" | "brewing_stand" | "beacon" | "anvil" | "hopper" | "shulker_box" => kind.clone(),
                    _ => return Some(None),
                };
                let id = m.b_tables.registry("menu").and_then(|r| r.id(&menu))?;
                v.set("inventoryType", V::Int(i64::from(id)));
                Some("open_window".into())
            }
            _ => return None,
        })
    }

    fn legacy_item(&self, v: &V) -> V {
        let m = self.m;
        let Some(l) = &m.legacy else { return empty_slot() };
        let id = v.get("blockId").and_then(V::int).unwrap_or(-1) as i32;
        if id < 0 {
            return empty_slot();
        }
        let damage = v.get("itemDamage").and_then(V::int).unwrap_or(0) as i32;
        let count = v.get("itemCount").and_then(V::int).unwrap_or(1).max(1);
        let (item, durability) = match l.items.get(&(id, damage)) {
            Some(&i) => (i, 0),
            None => match l.items.get(&(id, 0)) {
                Some(&i) => (i, damage),
                None => return empty_slot(),
            },
        };
        let mut components = match v.get("nbtData") {
            Some(V::Nbt(Some(t))) => nbt_components(t),
            _ => Vec::new(),
        };
        if durability > 0 {
            components.push(component("damage", V::Int(i64::from(durability))));
        }
        V::Obj(vec![
            ("itemCount".into(), V::Int(count)),
            ("itemId".into(), V::Int(i64::from(item))),
            ("components".into(), V::Arr(components)),
            ("removeComponents".into(), V::Arr(Vec::new())),
        ])
    }

    fn legacy_configuration(&mut self, id: i32, body: &[u8], out: &mut Output) {
        let m = self.m;
        let name = m.b.name("configuration", S, id).unwrap_or_default().to_owned();
        match name.as_str() {
            "finish_configuration" => {
                self.client = Phase::Play;
                out.deferred = std::mem::take(&mut self.held);
            }
            "settings" | "custom_payload" => {
                let Some(id) = m.a.id("play", S, &name) else { return };
                let converted = m
                    .b
                    .reader("configuration", S)
                    .read_packet(&name, body, &mut |_, _| {})
                    .and_then(|v| m.a.reader("play", S).write_packet(&name, id, &v));
                match converted {
                    Ok(b) => out.server.push(b),
                    Err(e) => tracing::warn!(packet = %name, "client packet not converted: {e:#}"),
                }
            }
            _ => {}
        }
    }

    fn legacy_synth(&mut self, codec: Option<&Tag>) -> Result<Vec<BytesMut>> {
        let m = self.m;
        if let Some(codec) = codec {
            self.dynamic = codec_names(codec);
            self.server_dims = codec_dimensions(codec);
            self.dim_elements = codec_elements(codec);
        }
        if self.m.v < 755 && self.server_dims.is_empty() {
            self.server_dims = ["overworld", "overworld_caves", "the_nether", "the_end"]
                .iter()
                .map(|n| (n.to_string(), 0, 256))
                .collect();
        }
        if let Some(l) = &self.m.legacy {
            self.dynamic.insert("worldgen/biome".into(), l.biomes.clone());
        }
        if !self.dynamic.contains_key("worldgen/biome") {
            for name in ["worldgen/biome", "biome"] {
                if let Some(r) = self.m.a_tables.registry(name) {
                    self.dynamic.insert("worldgen/biome".into(), r.entries.iter().map(|e| short(e)).collect());
                    break;
                }
            }
        }
        let mut out = Vec::new();
        let ctx = m.b.reader("configuration", C);
        let id = m.b.id("configuration", C, "registry_data").unwrap_or(7);
        for frame in &m.configuration {
            let mut r = R::new(frame);
            if r.varint()? != id {
                out.push(frame.clone());
                continue;
            }
            let mut v = ctx.read_packet("registry_data", r.rest(), &mut |_, _| {})?;
            if v.get("id").and_then(V::str) != Some("minecraft:dimension_type") {
                out.push(frame.clone());
                continue;
            }
            if let Some(V::Arr(entries)) = v.get_mut("entries") {
                let template = entries
                    .iter()
                    .find(|e| e.get("key").and_then(V::str) == Some("minecraft:overworld"))
                    .and_then(|e| e.get("value").cloned());
                for (name, min_y, height) in &self.server_dims {
                    let full = if name.contains(':') { name.clone() } else { format!("minecraft:{name}") };
                    let index = entries.iter().position(|e| e.get("key").and_then(V::str) == Some(full.as_str()));
                    let index = match index {
                        Some(i) => i,
                        None => {
                            let Some(t) = template.clone() else { continue };
                            entries.push(V::Obj(vec![("key".into(), V::Str(full.clone())), ("value".into(), t)]));
                            entries.len() - 1
                        }
                    };
                    if let Some(V::Opt(Some(value))) = entries[index].get_mut("value") {
                        if let V::Nbt(Some(Tag::Compound(f))) = value.as_mut() {
                            let set = |f: &mut Vec<(Vec<u8>, Tag)>, k: &str, x: i32| {
                                match f.iter_mut().find(|(n, _)| n == k.as_bytes()) {
                                    Some(slot) => slot.1 = Tag::Int(x),
                                    None => f.push((k.as_bytes().to_vec(), Tag::Int(x))),
                                }
                            };
                            let logical = f
                                .iter()
                                .find(|(n, _)| n == b"logical_height")
                                .and_then(|(_, t)| if let Tag::Int(i) = t { Some(*i) } else { None })
                                .unwrap_or(*height);
                            set(f, "min_y", *min_y);
                            set(f, "height", *height);
                            set(f, "logical_height", logical.min(*height));
                        }
                    }
                }
                self.dim_names = entries.iter().map(|e| short(e.get("key").and_then(V::str).unwrap_or_default())).collect();
                for (name, _, height) in &self.server_dims {
                    self.heights.insert(short(name), *height);
                }
            }
            out.push(ctx.write_packet("registry_data", id, &v)?);
        }
        Ok(out)
    }

    fn raw(&self, state: &str, dir: &str, name: &str, body: &[u8]) -> Option<BytesMut> {
        let id = self.m.b.id(state, dir, name)?;
        let mut b = packet(id);
        b.extend_from_slice(body);
        Some(b)
    }

    fn raw_back(&self, state: &str, name: &str, body: &[u8]) -> Option<BytesMut> {
        let id = self.m.a.id(state, S, name)?;
        let mut b = packet(id);
        b.extend_from_slice(body);
        Some(b)
    }

    fn clientbound(&mut self, id: i32, body: &[u8], out: &mut Output) -> Result<()> {
        let m = self.m;
        if self.server == Phase::Config {
            let name = m.a.name("configuration", C, id).ok_or_else(|| anyhow!("Unknown config packet {id}"))?.to_owned();
            let ctx = m.a.reader("configuration", C);
            match name.as_str() {
                "select_known_packs" => {
                    if let Some(b) = self.raw_back("configuration", "select_known_packs", body) {
                        out.server.push(b);
                    }
                }
                "registry_data" => {
                    let v = ctx.read_packet(&name, body, &mut |_, _| {})?;
                    if let Some(V::Nbt(Some(codec))) = v.get("codec") {
                        self.dynamic.extend(codec_names(codec));
                        return Ok(());
                    }
                    let registry = short(v.get("id").and_then(V::str).unwrap_or_default());
                    let names = match v.get("entries") {
                        Some(V::Arr(e)) => e
                            .iter()
                            .map(|e| short(e.get("key").and_then(V::str).unwrap_or_default()))
                            .collect(),
                        _ => Vec::new(),
                    };
                    self.dynamic.insert(registry, names);
                }
                "tags" | "feature_flags" => {}
                "finish_configuration" => {
                    out.client.extend(m.configuration.iter().cloned());
                    self.server = Phase::Play;
                }
                _ => {
                    if let Some(b) = self.raw("configuration", C, &name, body) {
                        out.client.push(b);
                    }
                }
            }
            return Ok(());
        }
        let name = m.a.name("play", C, id).ok_or_else(|| anyhow!("Unknown play packet {id}"))?.to_owned();
        if m.raw.contains(name.as_str()) {
            if let Some(b) = self.raw("play", C, &name, body) {
                out.client.push(b);
            }
            return Ok(());
        }
        match name.as_str() {
            "map_chunk" => {
                if let Some(b) = self.chunk(body)? {
                    out.client.push(b);
                }
                return Ok(());
            }
            "start_configuration" => {
                self.server = Phase::Config;
                self.dynamic.clear();
                if let Some(b) = self.raw("play", C, &name, body) {
                    out.client.push(b);
                }
                return Ok(());
            }
            "tags" | "chunk_biomes" | "declare_recipes" | "recipe_book_add" | "recipe_book_settings"
            | "debug_sample" => return Ok(()),
            _ => {}
        }
        let ctx = m.a.reader("play", C);
        let read = {
            let me = &*self;
            ctx.read_packet(&name, body, &mut |n, v| me.hook(n, v))
        };
        let mut v = match read {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(packet = %name, hex = %body.iter().take(48).map(|b| format!("{b:02x}")).collect::<String>(), "1.21.4 packet not readable: {e:#}");
                return Ok(());
            }
        };
        if m.v < 770 {
            walk_nbt(&mut v);
        }
        let target = self.transform(&name, &mut v);
        let extra = std::mem::take(&mut self.after);
        let Some(target) = target else {
            self.write_after(extra, out);
            return Ok(());
        };
        let bctx = m.b.reader("play", C);
        let Some(new_id) = m.b.id("play", C, &target) else { return Ok(()) };
        match bctx.write_packet(&target, new_id, &v) {
            Ok(b) => {
                out.client.push(b);
                if self.legacy && (target == "login" || target == "respawn") {
                    if let Some(id) = m.b.id("play", C, "game_state_change") {
                        let mut e = packet(id);
                        e.put_u8(13);
                        e.put_f32(0.0);
                        out.client.push(e);
                    }
                }
            }
            Err(e) => tracing::warn!(packet = %target, "1.21.4 packet dropped: {e:#}"),
        }
        self.write_after(extra, out);
        Ok(())
    }

    fn transform(&mut self, name: &str, v: &mut V) -> Option<String> {
        if let (Some(meta @ V::Arr(_)), Some(eid)) = (v.get("metadata").cloned(), v.get("entityId").and_then(V::int)) {
            if name != "entity_metadata" {
                v.remove("metadata");
                self.pending_meta = Some((eid, meta));
            }
        }
        let result = self.transform_inner(name, v);
        if let Some((eid, meta)) = self.pending_meta.take() {
            let mut mv = V::Obj(vec![("entityId".into(), V::Int(eid)), ("metadata".into(), meta)]);
            if let Some(n) = self.transform_inner("entity_metadata", &mut mv) {
                self.after.push((n, mv));
            }
        }
        result
    }

    fn transform_inner(&mut self, name: &str, v: &mut V) -> Option<String> {
        let m = self.m;
        if m.legacy.is_some() {
            if let Some(target) = self.transform_legacy(name, v) {
                return target;
            }
        }
        match name {
            "spawn_entity" => {
                let eid = v.get("entityId").and_then(V::int)?;
                let old = v.get("type").and_then(V::int)?;
                let new = m.map("entity_type", old)?;
                v.set("type", V::Int(new));
                let type_name = m.entity_names_a.get(old as usize).cloned().unwrap_or_default();
                if type_name == "falling_block" {
                    let s = v.get("objectData").and_then(V::int).unwrap_or(0);
                    v.set("objectData", V::Int(m.state(s)));
                }
                self.entities.insert(eid, type_name);
                vec3(v, "velocity", 8000.0);
            }
            "spawn_entity_living" | "named_entity_spawn" => {
                let eid = v.get("entityId").and_then(V::int)?;
                let (type_name, new) = if name == "named_entity_spawn" {
                    ("player".to_owned(), m.entity_names_b.iter().position(|n| n == "player")? as i64)
                } else {
                    let old = v.get("type").and_then(V::int)?;
                    (m.entity_names_a.get(old as usize).cloned().unwrap_or_default(), m.map("entity_type", old)?)
                };
                self.entities.insert(eid, type_name);
                let uuid = v.remove("entityUUID").or_else(|| v.remove("playerUUID")).unwrap_or(V::Uuid([0; 16]));
                let yaw = v.get("yaw").cloned().unwrap_or(V::Int(0));
                let head = v.get("headPitch").cloned().unwrap_or_else(|| yaw.clone());
                v.set("objectUUID", uuid);
                v.set("type", V::Int(new));
                v.set("headPitch", head);
                v.set("objectData", V::Int(0));
                if v.get("velocity").is_none() {
                    v.set("velocity", V::Obj(vec![("x".into(), V::Int(0)), ("y".into(), V::Int(0)), ("z".into(), V::Int(0))]));
                }
                vec3(v, "velocity", 8000.0);
                return Some("spawn_entity".into());
            }
            "title" => {
                let action = v.get("action").and_then(V::int).unwrap_or(-1);
                let text = v.get("text").cloned().unwrap_or(V::Str(String::new()));
                let packet = match (action, m.v >= 315) {
                    (0, _) => ("set_title_text", V::Obj(vec![("text".into(), text)])),
                    (1, _) => ("set_title_subtitle", V::Obj(vec![("text".into(), text)])),
                    (2, true) => ("action_bar", V::Obj(vec![("text".into(), text)])),
                    (3, true) | (2, false) => ("set_title_time", v.clone()),
                    (4, true) | (3, false) => ("clear_titles", V::Obj(vec![("reset".into(), V::Bool(false))])),
                    _ => ("clear_titles", V::Obj(vec![("reset".into(), V::Bool(true))])),
                };
                *v = packet.1;
                return Some(packet.0.into());
            }
            "player_info" if !matches!(v.get("action"), Some(V::Obj(_))) => {
                let action = match v.get("action") {
                    Some(V::Str(s)) => s.clone(),
                    Some(V::Int(i)) => ["add_player", "update_game_mode", "update_latency", "update_display_name", "remove_player"]
                        .get(*i as usize)
                        .map_or_else(String::new, |s| (*s).to_owned()),
                    _ => String::new(),
                };
                let data = match v.get("data") {
                    Some(V::Arr(d)) => d.clone(),
                    _ => Vec::new(),
                };
                if action == "remove_player" {
                    let players = data.iter().filter_map(|e| e.get("uuid").cloned()).collect();
                    *v = V::Obj(vec![("players".into(), V::Arr(players))]);
                    return Some("player_remove".into());
                }
                let flags: &[&str] = match action.as_str() {
                    "add_player" => &["add_player", "update_game_mode", "update_listed", "update_latency", "update_display_name"],
                    "update_game_mode" => &["update_game_mode"],
                    "update_latency" => &["update_latency"],
                    _ => &["update_display_name"],
                };
                let entries = data
                    .into_iter()
                    .map(|e| {
                        let mut out = vec![("uuid".to_owned(), e.get("uuid").cloned().unwrap_or(V::Uuid([0; 16])))];
                        if action == "add_player" {
                            out.push((
                                "player".into(),
                                V::Obj(vec![
                                    ("name".into(), e.get("name").cloned().unwrap_or(V::Str(String::new()))),
                                    ("properties".into(), e.get("properties").cloned().unwrap_or(V::Arr(Vec::new()))),
                                ]),
                            ));
                            out.push(("listed".into(), V::Int(1)));
                        }
                        out.push(("gamemode".into(), e.get("gamemode").cloned().unwrap_or(V::Int(0))));
                        out.push(("latency".into(), e.get("ping").or_else(|| e.get("latency")).cloned().unwrap_or(V::Int(0))));
                        out.push(("displayName".into(), e.get("displayName").cloned().unwrap_or(V::Opt(None))));
                        V::Obj(out)
                    })
                    .collect();
                let mut bits = vec![("_value".to_owned(), V::Int(0))];
                for f in flags {
                    bits.push(((*f).to_owned(), V::Bool(true)));
                }
                *v = V::Obj(vec![("action".into(), V::Obj(bits)), ("data".into(), V::Arr(entries))]);
                return Some("player_info".into());
            }
            "chat" => {
                let position = v.get("position").and_then(V::int).unwrap_or(0);
                let content = v.remove("message").unwrap_or(V::Str(String::new()));
                *v = V::Obj(vec![("content".into(), content), ("isActionBar".into(), V::Bool(position == 2))]);
                return Some("system_chat".into());
            }
            "system_chat" if v.get("isActionBar").is_none() => {
                let kind = v.get("type").and_then(V::int).unwrap_or(1);
                v.set("isActionBar", V::Bool(kind == 2));
            }
            "player_chat" if v.get("index").is_none() && v.get("globalIndex").is_none() => {
                let sender = v.get("senderName").or_else(|| v.get("networkName")).cloned();
                let content = v
                    .get("unsignedChatContent")
                    .and_then(|u| if let V::Opt(Some(x)) = u { Some((**x).clone()) } else { None })
                    .or_else(|| v.get("formattedMessage").and_then(|f| if let V::Opt(Some(x)) = f { Some((**x).clone()) } else { None }))
                    .or_else(|| v.get("signedChatContent").cloned())
                    .or_else(|| v.get("plainMessage").cloned());
                let text = |x: &V| match x {
                    V::Str(s) => text::json(s),
                    V::Nbt(Some(t)) => t.clone(),
                    _ => text::s(""),
                };
                let plain_name = sender.as_ref().map(text).unwrap_or_else(|| text::s(""));
                let message = match content.as_ref() {
                    Some(V::Str(s)) if v.get("plainMessage").is_some_and(|p| p == &V::Str(s.clone())) => text::s(s),
                    Some(x) => text(x),
                    None => text::s(""),
                };
                let line = Tag::Compound(vec![
                    (b"text".to_vec(), text::s("")),
                    (b"extra".to_vec(), Tag::List(10, vec![
                        Tag::Compound(vec![(b"text".to_vec(), text::s("<"))]),
                        as_compound(plain_name),
                        Tag::Compound(vec![(b"text".to_vec(), text::s("> "))]),
                        as_compound(message),
                    ])),
                ]);
                *v = V::Obj(vec![("content".into(), V::Nbt(Some(line))), ("isActionBar".into(), V::Bool(false))]);
                return Some("system_chat".into());
            }
            "spawn_entity_experience_orb" => {
                let eid = v.get("entityId").and_then(V::int)?;
                let kind = m.entity_names_b.iter().position(|n| n == "experience_orb")? as i64;
                self.entities.insert(eid, "experience_orb".into());
                let mut u = md5::compute(format!("omarproxy-orb-{eid}")).0;
                u[6] = (u[6] & 0x0f) | 0x30;
                u[8] = (u[8] & 0x3f) | 0x80;
                let f = |k: &str| v.get(k).cloned().unwrap_or(V::F64(0.0));
                *v = V::Obj(vec![
                    ("entityId".into(), V::Int(eid)),
                    ("objectUUID".into(), V::Uuid(u)),
                    ("type".into(), V::Int(kind)),
                    ("x".into(), f("x")),
                    ("y".into(), f("y")),
                    ("z".into(), f("z")),
                    ("velocity".into(), V::Obj(vec![("x".into(), V::F64(0.0)), ("y".into(), V::F64(0.0)), ("z".into(), V::F64(0.0))])),
                    ("pitch".into(), V::Int(0)),
                    ("yaw".into(), V::Int(0)),
                    ("headPitch".into(), V::Int(0)),
                    ("objectData".into(), V::Int(0)),
                ]);
                return Some("spawn_entity".into());
            }
            "entity_velocity" => vec3(v, "velocity", 8000.0),
            "entity_destroy" => {
                if let Some(V::Arr(ids)) = v.get("entityIds") {
                    for i in ids {
                        if let Some(i) = i.int() {
                            self.entities.remove(&i);
                        }
                    }
                }
            }
            "explosion" if v.get("center").is_none() => {
                let center = V::Obj(vec![
                    ("x".into(), v.get("x")?.clone()),
                    ("y".into(), v.get("y")?.clone()),
                    ("z".into(), v.get("z")?.clone()),
                ]);
                v.set("center", center);
                v.set("radius", V::F32(4.0));
                v.set("blockCount", V::Int(0));
                v.set("blockParticles", V::Arr(Vec::new()));
            }
            "login" | "respawn" => {
                if name == "login" {
                    self.player_id = v.get("entityId").and_then(V::int).unwrap_or(0);
                }
                if self.legacy && name == "login" {
                    let codec = match v.remove("dimensionCodec") {
                        Some(V::Nbt(Some(t))) => Some(t),
                        _ => None,
                    };
                    match self.legacy_synth(codec.as_ref()) {
                        Ok(frames) => self.synth = frames,
                        Err(e) => tracing::warn!("configuration not built: {e:#}"),
                    }
                    self.logged = true;
                }
                let named_dim = if v.get("worldState").is_none() {
                    let mut ws = Vec::new();
                    let dim = v.remove("worldType").or_else(|| v.remove("dimension"));
                    if let Some(V::Int(mode)) = v.get("gameMode").cloned() {
                        if v.get("isHardcore").is_none() {
                            v.set("isHardcore", V::Bool(mode & 8 != 0));
                        }
                        v.set("gameMode", V::Int(mode & 7));
                    }
                    if v.get("previousGameMode").is_none() && v.get("previousGamemode").is_none() {
                        v.set("previousGameMode", V::Int(255));
                    }
                    if let Some(level) = v.get("levelType").and_then(V::str) {
                        let flat = level.eq_ignore_ascii_case("flat");
                        v.set("isFlat", V::Bool(flat));
                    }
                    let dim = match dim {
                        Some(V::Int(d)) => {
                            let name = match d {
                                -1 => "the_nether",
                                1 => "the_end",
                                _ => "overworld",
                            };
                            if v.get("worldName").is_none() {
                                v.set("worldName", V::Str(format!("minecraft:{name}")));
                            }
                            name.to_owned()
                        }
                        Some(V::Str(s)) => short(&s),
                        Some(V::Nbt(Some(t))) => self.dimension_by_element(&t),
                        _ => "overworld".into(),
                    };
                    ws.push(("dimension".to_owned(), V::Int(0)));
                    for (from, to) in [
                        ("worldName", "name"),
                        ("hashedSeed", "hashedSeed"),
                        ("gameMode", "gamemode"),
                        ("gamemode", "gamemode"),
                        ("previousGameMode", "previousGamemode"),
                        ("previousGamemode", "previousGamemode"),
                        ("worldName", "name"),
                        ("isDebug", "isDebug"),
                        ("isFlat", "isFlat"),
                        ("death", "death"),
                        ("portalCooldown", "portalCooldown"),
                    ] {
                        if let Some(x) = v.remove(from) {
                            ws.push((to.to_owned(), x));
                        }
                    }
                    v.set("worldState", V::Obj(ws));
                    Some(dim)
                } else {
                    None
                };
                if let Some(V::Bool(keep)) = v.get("copyMetadata") {
                    let keep = *keep;
                    v.set("copyMetadata", V::Int(if keep { 3 } else { 0 }));
                }
                let ws = v.get_mut("worldState")?;
                if ws.get("seaLevel").is_none() {
                    ws.set("seaLevel", V::Int(63));
                }
                let dim = ws.get("dimension").and_then(V::int).unwrap_or(0);
                let new = match &named_dim {
                    Some(name) => self.dim_names.iter().position(|x| x == name).unwrap_or(0) as i64,
                    None => self.dynamic_id("dimension_type", dim).unwrap_or(0),
                };
                ws.set("dimension", V::Int(new));
                self.world = ws.get("name").and_then(V::str).unwrap_or("minecraft:overworld").to_owned();
                let dim_name = self.dim_names.get(new as usize).cloned().unwrap_or_default();
                self.skylight = !matches!(dim_name.as_str(), "the_nether" | "the_end");
                self.sections = (self.heights.get(&dim_name).copied().unwrap_or(384) / 16).clamp(1, 256) as usize;
                if let Some(V::Opt(Some(death))) = ws.get_mut("death") {
                    let d = death.remove("dimensionName").unwrap_or(V::Str(String::new()));
                    let l = death.remove("location").unwrap_or(V::Void);
                    **death = V::Obj(vec![("dimensionName".into(), d), ("location".into(), l)]);
                }
                self.entities.clear();
            }
            "update_light" if matches!(v.get("skyLightMask"), Some(V::Int(_))) => {
                let mask = |v: &V, k: &str| v.get(k).and_then(V::int).unwrap_or(0) as u32 as i64;
                let (sky, block) = (mask(v, "skyLightMask"), mask(v, "blockLightMask"));
                for k in ["skyLightMask", "blockLightMask", "emptySkyLightMask", "emptyBlockLightMask"] {
                    let x = mask(v, k);
                    v.set(k, V::Arr(if x == 0 { Vec::new() } else { vec![V::Int(x)] }));
                }
                if let Some(V::Bytes(data)) = v.remove("data") {
                    let mut r = R::new(&data);
                    let mut arrays = |count: u32| -> Vec<V> {
                        (0..count)
                            .map_while(|_| {
                                let n = r.len(4096).ok()?;
                                Some(V::Arr(r.take(n).ok()?.iter().map(|b| V::Int(i64::from(*b))).collect()))
                            })
                            .collect()
                    };
                    let s = arrays((sky as u64).count_ones());
                    let b = arrays((block as u64).count_ones());
                    v.set("skyLight", V::Arr(s));
                    v.set("blockLight", V::Arr(b));
                }
            }
            "sound_effect" | "entity_sound_effect" if matches!(v.get("soundId"), Some(V::Int(_))) => {
                if m.legacy.is_some() {
                    return None;
                }
                let old = v.remove("soundId").and_then(|x| x.int())?;
                let new = m.map("sound_event", old)?;
                v.set("sound", V::Obj(vec![("soundId".into(), V::Int(new))]));
            }
            "update_time" if v.get("clockUpdates").is_some() => {
                let clock = match v.get("clockUpdates") {
                    Some(V::Arr(c)) => c.first().cloned(),
                    _ => None,
                };
                let ticks = clock.as_ref().and_then(|c| c.get("totalTicks")).and_then(V::int).unwrap_or(0);
                let rate = match clock.as_ref().and_then(|c| c.get("rate")) {
                    Some(V::F32(r)) => *r,
                    _ => 1.0,
                };
                v.set("time", V::Int(ticks));
                v.set("tickDayTime", V::Bool(rate > 0.0));
            }
            "update_time" if v.get("tickDayTime").is_none() => {
                let time = v.get("time").and_then(V::int).unwrap_or(0);
                v.set("time", V::Int(time.wrapping_abs()));
                v.set("tickDayTime", V::Bool(time >= 0));
            }
            "entity_teleport" if v.get("dx").is_none() => {
                let angle = |x: Option<&V>| x.and_then(V::int).unwrap_or(0) as f32 * 360.0 / 256.0;
                let (yaw, pitch) = (angle(v.get("yaw")), angle(v.get("pitch")));
                v.set("yaw", V::F32(yaw));
                v.set("pitch", V::F32(pitch));
                for k in ["dx", "dy", "dz"] {
                    v.set(k, V::F64(0.0));
                }
                v.set(
                    "flags",
                    V::Obj(vec![("_value".into(), V::Int(32 | 64 | 128))]),
                );
            }
            "position" if v.get("dx").is_none() => {
                let f = match v.get("flags") {
                    Some(V::Obj(_)) => v.get("flags").and_then(|f| f.get("_value")).and_then(V::int).unwrap_or(0),
                    other => other.and_then(V::int).unwrap_or(0),
                } & 0x1f;
                for k in ["dx", "dy", "dz"] {
                    v.set(k, V::F64(0.0));
                }
                v.set("flags", V::Obj(vec![("_value".into(), V::Int(f | (f & 7) << 5))]));
            }
            "advancements" if v.get("showAdvancements").is_none() => v.set("showAdvancements", V::Bool(true)),
            "player_rotation" if v.get("relativeYaw").is_none() => {
                v.set("relativeYaw", V::Bool(false));
                v.set("relativePitch", V::Bool(false));
            }
            "spawn_position" if v.get("globalPos").is_none() => {
                let location = v.get("location")?.clone();
                let angle = v.get("angle").cloned().unwrap_or(V::F32(0.0));
                *v = V::Obj(vec![
                    (
                        "globalPos".into(),
                        V::Obj(vec![("dimensionName".into(), V::Str(self.world.clone())), ("location".into(), location)]),
                    ),
                    ("yaw".into(), angle),
                    ("pitch".into(), V::F32(0.0)),
                ]);
            }
            "teams" if matches!(v.get("mode"), Some(V::Int(_))) => {
                let mode = v.get("mode").and_then(V::int).unwrap_or(0);
                let mode_name = ["add", "remove", "change", "join", "leave"].get(mode as usize)?;
                v.set("mode", V::Str((*mode_name).into()));
                if mode == 0 || mode == 2 {
                    let ff = v.get("friendlyFire").and_then(V::int).unwrap_or(0);
                    v.set("flags", V::Obj(vec![("_value".into(), V::Int(ff))]));
                    let snake = |s: &str| -> String {
                        let mut out = String::new();
                        for ch in s.chars() {
                            if ch.is_ascii_uppercase() {
                                out.push('_');
                                out.push(ch.to_ascii_lowercase());
                            } else {
                                out.push(ch);
                            }
                        }
                        out
                    };
                    for key in ["nameTagVisibility", "collisionRule"] {
                        let s = v.get(key).and_then(V::str).unwrap_or("always").to_owned();
                        v.set(key, V::Str(snake(&s)));
                    }
                }
            }
            "move_minecart" => {
                if let Some(V::Arr(steps)) = v.get_mut("steps") {
                    for s in steps {
                        if let Some(x) = s.remove("movement") {
                            s.set("velocity", x);
                        }
                    }
                }
            }
            "entity_metadata" => {
                let eid = v.get("entityId").and_then(V::int)?;
                let kind = if eid == self.player_id {
                    "player".to_owned()
                } else {
                    self.entities.get(&eid)?.clone()
                };
                let new_kind = if kind == "player" { "player".to_owned() } else {
                    let old = m.entity_names_a.iter().position(|n| *n == kind)? as i64;
                    m.entity_names_b.get(m.map("entity_type", old)? as usize)?.clone()
                };
                let (ka, kb) = (m.meta_a.get(&kind)?, m.meta_b.get(&new_kind)?);
                let adjusted: Vec<String>;
                let ka = if m.v < 755 {
                    adjusted = ka
                        .iter()
                        .filter(|k| {
                            *k != "ticks_frozen"
                                && !(m.v < 573 && *k == "stinger_count")
                                && !(m.v < 477 && *k == "pose")
                                && !(m.v < 393 && *k == "sleeping_pos")
                                && !(m.v < 210 && *k == "no_gravity")
                        })
                        .cloned()
                        .collect();
                    &adjusted
                } else {
                    ka
                };
                if m.v < 107 {
                    if let Some(V::Arr(entries)) = v.get_mut("metadata") {
                        let living = kb.iter().any(|k| k == "health");
                        let player = new_kind == "player";
                        let mut kept = Vec::new();
                        for e in entries.drain(..) {
                            let key = e.get("key").and_then(V::int).unwrap_or(-1);
                            let value = e.get("value").cloned().unwrap_or(V::Void);
                            let (field, kind, value) = match key {
                                0 => ("shared_flags", "byte", value),
                                2 => {
                                    let name = value.str().unwrap_or_default().to_owned();
                                    let v = if name.is_empty() {
                                        V::Opt(None)
                                    } else {
                                        V::Opt(Some(Box::new(V::Nbt(Some(crate::ui::theme::join(crate::ui::theme::legacy(&name)))))))
                                    };
                                    ("custom_name", "optional_component", v)
                                }
                                3 => ("custom_name_visible", "boolean", V::Bool(value.int().unwrap_or(0) != 0)),
                                6 if living => ("health", "float", value),
                                10 if player => ("player_mode_customisation", "byte", value),
                                _ => continue,
                            };
                            let Some(new_key) = kb.iter().position(|k| k == field) else { continue };
                            kept.push(V::Obj(vec![
                                ("key".into(), V::Int(new_key as i64)),
                                ("type".into(), V::Str(kind.into())),
                                ("value".into(), value),
                            ]));
                        }
                        if kept.is_empty() {
                            return None;
                        }
                        *entries = kept;
                    }
                    return Some(name.to_owned());
                }
                if let Some(V::Arr(entries)) = v.get_mut("metadata") {
                    let mut kept = Vec::new();
                    for mut e in entries.drain(..) {
                        let key = e.get("key").and_then(V::int).unwrap_or(-1);
                        let Some(field) = ka.get(key as usize) else { continue };
                        let Some(new_key) = kb.iter().position(|k| k == field) else { continue };
                        if let Some(n) = e.get("type").and_then(|t| if let V::Int(n) = t { Some(*n) } else { None }) {
                            match old_metadata_type(m.v, n) {
                                Some(name) => e.set("type", V::Str(name.into())),
                                None => continue,
                            }
                        }
                        let t = e.get("type").and_then(V::str).unwrap_or_default().to_owned();
                        if field == "custom_name" && t == "string" {
                            let name = e.get("value").and_then(V::str).unwrap_or_default().to_owned();
                            let value = if name.is_empty() {
                                V::Opt(None)
                            } else {
                                V::Opt(Some(Box::new(V::Nbt(Some(crate::ui::theme::join(crate::ui::theme::legacy(&name)))))))
                            };
                            e.set("type", V::Str("optional_component".into()));
                            e.set("value", value);
                        } else if field == "player_main_hand" {
                            let hand = e.get("value").and_then(V::int).unwrap_or(1);
                            e.set("type", V::Str("humanoid_arm".into()));
                            e.set("value", V::Int(hand));
                        } else if !matches!(
                            t.as_str(),
                            "byte" | "int" | "long" | "float" | "string" | "component" | "optional_component"
                                | "item_stack" | "boolean" | "rotations" | "block_pos" | "optional_block_pos"
                                | "direction" | "optional_uuid" | "block_state" | "optional_block_state"
                                | "particle" | "particles" | "villager_data" | "optional_unsigned_int" | "pose"
                                | "vector3" | "quaternion"
                        ) {
                            continue;
                        }
                        if t == "block_state" || t == "optional_block_state" {
                            if let Some(s) = e.get("value").and_then(V::int) {
                                if s != 0 || t == "block_state" {
                                    e.set("value", V::Int(m.state(s)));
                                }
                            }
                        }
                        e.set("key", V::Int(new_key as i64));
                        kept.push(e);
                    }
                    let ctx = m.b.reader("play", C);
                    kept.retain(|e| ctx.write_type("entityMetadataEntry", e, &mut BytesMut::new()).is_ok());
                    if kept.is_empty() {
                        return None;
                    }
                    *entries = kept;
                }
            }
            "entity_update_attributes" => {
                if let Some(V::Arr(props)) = v.get_mut("properties") {
                    for p in props.iter_mut() {
                        if let Some(name) = p.remove("name") {
                            let key = short(name.str().unwrap_or_default());
                            p.set("key", V::Str(key));
                        }
                        if let Some(V::Arr(mods)) = p.get_mut("modifiers") {
                            for md in mods.iter_mut() {
                                if let Some(V::Uuid(u)) = md.remove("uuid") {
                                    md.set("id", V::Str(format!("minecraft:{}", uuid::Uuid::from_bytes(u))));
                                }
                            }
                        }
                    }
                    let ctx = m.b.reader("play", C);
                    let probe = |p: &V| {
                        let one = V::Obj(vec![("entityId".into(), V::Int(0)), ("properties".into(), V::Arr(vec![p.clone()]))]);
                        ctx.write_packet("entity_update_attributes", 0, &one).is_ok()
                    };
                    props.retain(probe);
                }
            }
            "entity_effect" | "remove_entity_effect" => {
                let old = v.get("effectId").and_then(V::int)?;
                v.set("effectId", V::Int(m.map("mob_effect", old)?));
            }
            "block_change" => {
                let s = v.get("type").and_then(V::int)?;
                v.set("type", V::Int(m.state(s)));
            }
            "multi_block_change" => {
                if let Some(V::Arr(records)) = v.get_mut("records") {
                    for rec in records.iter_mut() {
                        if let Some(x) = rec.int() {
                            *rec = V::Int(m.state(x >> 12) << 12 | (x & 0xfff));
                        }
                    }
                }
            }
            "block_action" => {
                let b = v.get("blockId").and_then(V::int)?;
                v.set("blockId", V::Int(m.map("block", b)?));
            }
            "tile_entity_data" => {
                let t = v.get("action").and_then(V::int)?;
                v.set("action", V::Int(m.map("block_entity_type", t)?));
                if m.v < 770 {
                    if let Some(V::Nbt(Some(tag))) = v.get_mut("nbtData") {
                        fix_block_entity(tag);
                    }
                }
            }
            "world_event" => {
                if v.get("effectId").and_then(V::int) == Some(2001) {
                    let s = v.get("data").and_then(V::int).unwrap_or(0);
                    v.set("data", V::Int(m.state(s)));
                }
            }
            "open_window" => {
                let t = v.get("inventoryType").and_then(V::int)?;
                v.set("inventoryType", V::Int(m.map("menu", t)?));
            }
            "damage_event" => {
                let t = v.get("sourceTypeId").and_then(V::int)?;
                v.set("sourceTypeId", V::Int(self.dynamic_id("damage_type", t)?));
            }
            "player_chat" | "profileless_chat" => {
                let holder = v.get_mut("type")?;
                if let Some(id) = holder.get("chatType").and_then(V::int).or_else(|| holder.int()) {
                    let new = self.dynamic_id("chat_type", id)?;
                    *holder = V::Obj(vec![("chatType".into(), V::Int(new))]);
                }
                if name == "player_chat" {
                    v.set("globalIndex", V::Int(self.chat_index));
                    self.chat_index += 1;
                }
            }
            _ => {}
        }
        Some(name.to_owned())
    }

    fn chunk(&mut self, body: &[u8]) -> Result<Option<BytesMut>> {
        let m = self.m;
        let ctx = m.a.reader("play", C);
        let read = {
            let me = &*self;
            ctx.read_packet("map_chunk", body, &mut |n, v| me.hook(n, v))
        };
        let mut v = match read {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("1.21.4 chunk not readable: {e:#}");
                return Ok(None);
            }
        };
        let mut maps = Vec::new();
        if let Some(V::Nbt(Some(Tag::Compound(f)))) = v.get("heightmaps") {
            for (k, t) in f {
                let kind = match k.as_slice() {
                    b"WORLD_SURFACE" => "world_surface",
                    b"MOTION_BLOCKING" => "motion_blocking",
                    b"MOTION_BLOCKING_NO_LEAVES" => "motion_blocking_no_leaves",
                    b"OCEAN_FLOOR" => "ocean_floor",
                    _ => continue,
                };
                if let Tag::Longs(l) = t {
                    maps.push(V::Obj(vec![
                        ("type".into(), V::Str(kind.into())),
                        ("data".into(), V::Arr(l.iter().map(|x| V::Int(*x)).collect())),
                    ]));
                }
            }
        }
        if matches!(v.get("heightmaps"), Some(V::Nbt(_))) {
            v.set("heightmaps", V::Arr(maps));
        }
        let data = match v.get("chunkData") {
            Some(V::Bytes(b)) => b.clone(),
            _ => return Ok(None),
        };
        if m.v < 107 {
            let x = v.get("x").and_then(V::int).unwrap_or(0);
            let z = v.get("z").and_then(V::int).unwrap_or(0);
            let mask = v.get("bitMap").and_then(V::int).unwrap_or(0) as u16;
            if matches!(v.get("groundUp"), Some(V::Bool(false))) {
                return Ok(None);
            }
            let mut r = R::new(&data);
            let Some(c) = self.chunk_18(x, z, mask, self.skylight, &mut r) else { return Ok(None) };
            let id = m.b.id("play", C, "map_chunk").ok_or_else(|| anyhow!("No map_chunk"))?;
            return Ok(m.b.reader("play", C).write_packet("map_chunk", id, &c).ok());
        }
        if v.get("bitMap").is_some() {
            if m.legacy.is_some() {
                return Ok(self.chunk_legacy(v, &data));
            }
            return Ok(self.chunk_117(v, &data));
        }
        let sections = match self.sections_convert(&data) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("1.21.4 chunk not converted: {e:#}");
                return Ok(None);
            }
        };
        v.set("chunkData", V::Bytes(sections.to_vec()));
        let id = m.b.id("play", C, "map_chunk").ok_or_else(|| anyhow!("No map_chunk"))?;
        Ok(Some(m.b.reader("play", C).write_packet("map_chunk", id, &v)?))
    }

    fn biome_bits_a(&self) -> u32 {
        ceil_log2(self.dynamic.get("worldgen/biome").map_or(64, Vec::len))
    }

    fn biome(&self, old: i64) -> i64 {
        self.dynamic_id("worldgen/biome", old)
            .or_else(|| {
                let name = self.dynamic.get("worldgen/biome")?.get(usize::try_from(old).ok()?)?;
                let renamed = crate::translation::v1_16_5::data::biome_rename(name);
                self.m.names.get("worldgen/biome")?.iter().position(|n| n == renamed).map(|i| i as i64)
            })
            .or_else(|| self.m.names.get("worldgen/biome")?.iter().position(|n| n == "plains").map(|i| i as i64))
            .unwrap_or(0)
    }

    fn transform_17(&mut self, name: &str, v: &mut V) -> Option<Option<String>> {
        let m = self.m;
        let int = |v: &V, k: &str| v.get(k).and_then(V::int).unwrap_or(0);
        Some(match name {
            "position" => {
                if let Some(V::F64(y)) = v.get("y").cloned() {
                    v.set("y", V::F64(y - 1.62));
                }
                return None;
            }
            "named_entity_spawn" => {
                if let Some(V::Str(u)) = v.get("playerUUID").cloned() {
                    let id = uuid::Uuid::parse_str(&u).map(|u| *u.as_bytes()).unwrap_or([0; 16]);
                    v.set("playerUUID", V::Uuid(id));
                }
                return None;
            }
            "spawn_entity" => {
                if let Some(V::Obj(_)) = v.get("objectData") {
                    let data = v.get("objectData").and_then(|o| o.get("intField")).and_then(V::int).unwrap_or(0);
                    v.set("objectData", V::Int(data));
                }
                return None;
            }
            "block_change" => {
                let global = (int(v, "type") << 4) | (int(v, "metadata") & 15);
                v.set("type", V::Int(m.state(global)));
                Some("block_change".into())
            }
            "multi_block_change" => {
                let (cx, cz) = (int(v, "chunkX"), int(v, "chunkZ"));
                if let Some(V::Arr(records)) = v.get("records") {
                    for r in records {
                        let global = (int(r, "blockId") << 4) | (int(r, "metadata") & 15);
                        let location = V::Obj(vec![
                            ("x".into(), V::Int(cx * 16 + int(r, "x"))),
                            ("z".into(), V::Int(cz * 16 + int(r, "z"))),
                            ("y".into(), V::Int(int(r, "y"))),
                        ]);
                        self.after.push((
                            "block_change".into(),
                            V::Obj(vec![("location".into(), location), ("type".into(), V::Int(m.state(global)))]),
                        ));
                    }
                }
                None
            }
            "map_chunk" => {
                let full = !matches!(v.get("groundUp"), Some(V::Bool(false)));
                let (x, z) = (int(v, "x"), int(v, "z"));
                let (mask, add) = (int(v, "bitMap") as u16, int(v, "addBitMap") as u16);
                if let (true, Some(V::Bytes(data))) = (full, v.get("compressedChunkData")) {
                    if let Some(plain) = inflate(data) {
                        let mut r = R::new(&plain);
                        let skylight = self.skylight;
                        if let Some(c) = self.chunk_17(x, z, mask, add, skylight, &mut r) {
                            self.after.push(("map_chunk".into(), c));
                        }
                    }
                }
                None
            }
            "map_chunk_bulk" => {
                let skylight = matches!(v.get("skyLightSent"), Some(V::Bool(true)));
                if let (Some(V::Bytes(data)), Some(V::Arr(meta))) = (v.get("compressedChunkData"), v.get("meta")) {
                    if let Some(plain) = inflate(data) {
                        let mut r = R::new(&plain);
                        for col in meta.clone() {
                            let (x, z) = (int(&col, "x"), int(&col, "z"));
                            let (mask, add) = (int(&col, "bitMap") as u16, int(&col, "addBitMap") as u16);
                            match self.chunk_17(x, z, mask, add, skylight, &mut r) {
                                Some(c) => self.after.push(("map_chunk".into(), c)),
                                None => break,
                            }
                        }
                    }
                }
                None
            }
            "player_info" => {
                let name = v.get("playerName").and_then(V::str).unwrap_or_default().to_owned();
                let mut u = md5::compute(format!("OfflinePlayer:{name}")).0;
                u[6] = (u[6] & 0x0f) | 0x30;
                u[8] = (u[8] & 0x3f) | 0x80;
                let online = matches!(v.get("online"), Some(V::Bool(true)));
                if !online {
                    if !self.tab.remove(&name) {
                        return Some(None);
                    }
                    *v = V::Obj(vec![("players".into(), V::Arr(vec![V::Uuid(u)]))]);
                    return Some(Some("player_remove".into()));
                }
                let new = self.tab.insert(name.clone());
                let mut bits = vec![("_value".to_owned(), V::Int(0)), ("update_latency".to_owned(), V::Bool(true))];
                let mut entry = vec![("uuid".to_owned(), V::Uuid(u))];
                if new {
                    bits.push(("add_player".into(), V::Bool(true)));
                    bits.push(("update_listed".into(), V::Bool(true)));
                    entry.push((
                        "player".into(),
                        V::Obj(vec![("name".into(), V::Str(name)), ("properties".into(), V::Arr(Vec::new()))]),
                    ));
                    entry.push(("listed".into(), V::Int(1)));
                }
                entry.push(("latency".into(), V::Int(int(v, "ping"))));
                *v = V::Obj(vec![("action".into(), V::Obj(bits)), ("data".into(), V::Arr(vec![V::Obj(entry)]))]);
                Some("player_info".into())
            }
            "open_window" => {
                let menu = match int(v, "inventoryType") {
                    0 => format!("generic_9x{}", (int(v, "slotCount") / 9).clamp(1, 6)),
                    1 => "crafting".into(),
                    2 => "furnace".into(),
                    3 | 10 => "generic_3x3".into(),
                    4 => "enchantment".into(),
                    5 => "brewing_stand".into(),
                    6 => "merchant".into(),
                    7 => "beacon".into(),
                    8 => "anvil".into(),
                    9 => "hopper".into(),
                    _ => return Some(None),
                };
                let id = m.b_tables.registry("menu").and_then(|r| r.id(&menu))?;
                v.set("inventoryType", V::Int(i64::from(id)));
                Some("open_window".into())
            }
            "spawn_position" if v.get("location").is_none() => {
                let location = V::Obj(vec![("x".into(), V::Int(int(v, "x"))), ("y".into(), V::Int(int(v, "y"))), ("z".into(), V::Int(int(v, "z")))]);
                v.set("location", location);
                return None;
            }
            _ => return None,
        })
    }

    fn chunk_17(&self, x: i64, z: i64, mask: u16, add_mask: u16, skylight: bool, r: &mut R) -> Option<V> {
        let present: Vec<usize> = (0..16).filter(|i| mask & (1 << i) != 0).collect();
        let mut ids = Vec::new();
        for _ in &present {
            ids.push(r.take(4096).ok()?.to_vec());
        }
        let mut metas = Vec::new();
        for _ in &present {
            metas.push(r.take(2048).ok()?.to_vec());
        }
        let mut block_light = Vec::new();
        for _ in &present {
            block_light.push(r.take(2048).ok()?.to_vec());
        }
        let mut sky_light = Vec::new();
        if skylight {
            for _ in &present {
                sky_light.push(r.take(2048).ok()?.to_vec());
            }
        }
        let mut adds = vec![None; present.len()];
        for (k, &i) in present.iter().enumerate() {
            if add_mask & (1 << i) != 0 {
                adds[k] = Some(r.take(2048).ok()?.to_vec());
            }
        }
        let mut packed = Vec::with_capacity(present.len() * 8192 + present.len() * 4096 + 256);
        for (k, _) in present.iter().enumerate() {
            for idx in 0..4096 {
                let nib = |a: &[u8]| (a[idx / 2] >> ((idx & 1) * 4)) & 15;
                let add = adds[k].as_deref().map_or(0, nib) as u16;
                let id = u16::from(ids[k][idx]) | add << 8;
                let global = id << 4 | u16::from(nib(&metas[k]));
                packed.extend_from_slice(&global.to_le_bytes());
            }
        }
        for l in &block_light {
            packed.extend_from_slice(l);
        }
        for l in &sky_light {
            packed.extend_from_slice(l);
        }
        let biomes = r.take(256).map(<[u8]>::to_vec).unwrap_or_else(|_| vec![1; 256]);
        packed.extend_from_slice(&biomes);
        self.chunk_18(x, z, mask, skylight, &mut R::new(&packed))
    }

    fn chunk_18(&self, x: i64, z: i64, mask: u16, skylight: bool, r: &mut R) -> Option<V> {
        let m = self.m;
        let present: Vec<usize> = (0..16).filter(|i| mask & (1 << i) != 0).collect();
        let mut blocks = Vec::new();
        for _ in &present {
            let raw = r.take(8192).ok()?;
            let states: Vec<u32> = raw
                .chunks_exact(2)
                .map(|c| m.state(i64::from(u16::from_le_bytes([c[0], c[1]]))) as u32)
                .collect();
            blocks.push(states);
        }
        let mut block_light = Vec::new();
        for _ in &present {
            block_light.push(r.take(2048).ok()?.to_vec());
        }
        let mut sky_light = Vec::new();
        if skylight {
            for _ in &present {
                sky_light.push(r.take(2048).ok()?.to_vec());
            }
        }
        let biomes: Vec<u8> = r.take(256).map(<[u8]>::to_vec).unwrap_or_else(|_| vec![1; 256]);
        let biome_count = m.names.get("worldgen/biome").map_or(64, Vec::len);
        let plains = self.biome(-1);
        let mut out = BytesMut::new();
        for i in 0..self.sections.min(16) {
            match present.iter().position(|&p| p == i) {
                Some(k) => {
                    let states = &blocks[k];
                    let count = states.iter().filter(|s| !m.air.contains(&(**s as i32))).count();
                    out.put_i16(count as i16);
                    write_container(&mut out, states, 4, 8, m.state_bits);
                }
                None => {
                    out.put_i16(0);
                    out.put_u8(0);
                    write_varint(&mut out, m.air[0]);
                }
            }
            let cells: Vec<u32> = (0..64)
                .map(|c| {
                    let (bx, bz) = ((c & 3) * 4, ((c >> 2) & 3) * 4);
                    biomes.get(bz * 16 + bx).copied().map_or(plains, |b| self.biome(i64::from(b))) as u32
                })
                .collect();
            write_container(&mut out, &cells, 1, 3, ceil_log2(biome_count));
        }
        let light = |arrays: &[Vec<u8>]| -> (V, V) {
            let mut mask_bits = 0i64;
            for (k, _) in arrays.iter().enumerate() {
                mask_bits |= 1 << (present[k] + 1);
            }
            (
                V::Arr(if mask_bits == 0 { Vec::new() } else { vec![V::Int(mask_bits)] }),
                V::Arr(arrays.iter().map(|a| V::Arr(a.iter().map(|b| V::Int(i64::from(*b))).collect())).collect()),
            )
        };
        let (bm, ba) = light(&block_light);
        let (sm, sa) = light(&sky_light);
        Some(V::Obj(vec![
            ("x".into(), V::Int(x)),
            ("z".into(), V::Int(z)),
            ("heightmaps".into(), V::Arr(Vec::new())),
            ("chunkData".into(), V::Bytes(out.to_vec())),
            ("blockEntities".into(), V::Arr(Vec::new())),
            ("skyLightMask".into(), sm),
            ("blockLightMask".into(), bm),
            ("emptySkyLightMask".into(), V::Arr(Vec::new())),
            ("emptyBlockLightMask".into(), V::Arr(Vec::new())),
            ("skyLight".into(), sa),
            ("blockLight".into(), ba),
        ]))
    }

    fn chunk_bulk_18(&mut self, v: &V) {
        let skylight = matches!(v.get("skyLightSent"), Some(V::Bool(true)));
        let Some(V::Bytes(data)) = v.get("data") else { return };
        let Some(V::Arr(meta)) = v.get("meta") else { return };
        let mut r = R::new(data);
        for col in meta {
            let x = col.get("x").and_then(V::int).unwrap_or(0);
            let z = col.get("z").and_then(V::int).unwrap_or(0);
            let mask = col.get("bitMap").and_then(V::int).unwrap_or(0) as u16;
            match self.chunk_18(x, z, mask, skylight, &mut r) {
                Some(c) => self.after.push(("map_chunk".into(), c)),
                None => break,
            }
        }
    }

    fn chunk_legacy(&mut self, mut v: V, data: &[u8]) -> Option<BytesMut> {
        let m = self.m;
        if matches!(v.get("groundUp"), Some(V::Bool(false))) {
            return None;
        }
        let mask = v.remove("bitMap").and_then(|b| b.int()).unwrap_or(0) as u32;
        let biome_count = m.names.get("worldgen/biome").map_or(64, Vec::len);
        let plains = self.biome(-1);
        let skylight = self.skylight;
        let mut r = R::new(data);
        let mut sections: Vec<Option<(Vec<u32>, Vec<u8>, Option<Vec<u8>>)>> = Vec::new();
        let read = (|| -> Result<()> {
            for i in 0..16 {
                if mask & (1 << i) == 0 {
                    sections.push(None);
                    continue;
                }
                let bits = u32::from(r.u8()?);
                anyhow::ensure!((1..=32).contains(&bits), "Invalid bits {bits}");
                let n = r.len(4096)?;
                let mut palette = Vec::with_capacity(n);
                for _ in 0..n {
                    palette.push(r.varint()?);
                }
                let longs = r.len(4096)?;
                let raw = r.take(longs * 8)?;
                let words: Vec<u64> = raw.chunks_exact(8).map(|c| u64::from_be_bytes(c.try_into().unwrap_or([0; 8]))).collect();
                anyhow::ensure!(longs * 64 >= 4096 * bits as usize, "Short section");
                let mask = (1u64 << bits) - 1;
                let mut states = Vec::with_capacity(4096);
                for idx in 0..4096usize {
                    let bit = idx * bits as usize;
                    let (w, off) = (bit / 64, (bit % 64) as u32);
                    let mut x = words[w] >> off;
                    if off + bits > 64 {
                        x |= words[w + 1] << (64 - off);
                    }
                    let x = (x & mask) as usize;
                    let global = if bits <= 8 { palette.get(x).copied().unwrap_or(0) as i64 } else { x as i64 };
                    states.push(m.state(global) as u32);
                }
                let block = r.take(2048)?.to_vec();
                let sky = if skylight { Some(r.take(2048)?.to_vec()) } else { None };
                sections.push(Some((states, block, sky)));
            }
            Ok(())
        })();
        if let Err(e) = read {
            tracing::warn!("legacy chunk not converted: {e:#}");
            return None;
        }
        let biomes: Vec<u8> = if r.remaining() >= 256 { r.take(256).ok()?.to_vec() } else { vec![1; 256] };
        let mut out = BytesMut::new();
        let mut sky_list = Vec::new();
        let mut block_list = Vec::new();
        for (i, section) in sections.iter().enumerate().take(self.sections) {
            match section {
                Some((states, block, sky)) => {
                    let count = states.iter().filter(|s| !m.air.contains(&(**s as i32))).count();
                    out.put_i16(count as i16);
                    write_container(&mut out, states, 4, 8, m.state_bits);
                    block_list.push((i + 1, block.clone()));
                    if let Some(sky) = sky {
                        sky_list.push((i + 1, sky.clone()));
                    }
                }
                None => {
                    out.put_i16(0);
                    out.put_u8(0);
                    write_varint(&mut out, m.air[0]);
                }
            }
            let cells: Vec<u32> = (0..64)
                .map(|c| {
                    let (x, z) = ((c & 3) * 4, ((c >> 2) & 3) * 4);
                    let b = biomes.get(z * 16 + x).copied().map_or(plains, |b| self.biome(i64::from(b)));
                    b as u32
                })
                .collect();
            write_container(&mut out, &cells, 1, 3, ceil_log2(biome_count));
        }
        v.set("chunkData", V::Bytes(out.to_vec()));
        let entities: Vec<V> = match v.remove("blockEntities") {
            Some(V::Arr(list)) => list
                .into_iter()
                .filter_map(|e| {
                    let V::Nbt(Some(tag)) = e else { return None };
                    let int = |k: &str| match nbt_get(&tag, k) {
                        Some(Tag::Int(i)) => Some(i64::from(*i)),
                        _ => None,
                    };
                    let (x, y, z) = (int("x")?, int("y")?, int("z")?);
                    let id = match nbt_get(&tag, "id")? {
                        Tag::String(s) => legacy_block_entity(&text::from_mutf8(s)),
                        _ => return None,
                    };
                    let kind = m.b_tables.registry("block_entity_type")?.id(id)?;
                    let tag = crate::translation::v1_16_5::chunk::block_entity_nbt(id, tag);
                    Some(V::Obj(vec![
                        ("x".into(), V::Int(x & 15)),
                        ("z".into(), V::Int(z & 15)),
                        ("y".into(), V::Int(y)),
                        ("type".into(), V::Int(i64::from(kind))),
                        ("nbtData".into(), V::Nbt(Some(tag))),
                    ]))
                })
                .collect(),
            _ => Vec::new(),
        };
        v.set("blockEntities", V::Arr(entities));
        let light = |list: &[(usize, Vec<u8>)]| -> (V, V) {
            let mut mask = 0i64;
            for (i, _) in list {
                mask |= 1 << i;
            }
            (
                V::Arr(if mask == 0 { Vec::new() } else { vec![V::Int(mask)] }),
                V::Arr(list.iter().map(|(_, a)| V::Arr(a.iter().map(|b| V::Int(i64::from(*b))).collect())).collect()),
            )
        };
        let (sm, sa) = light(&sky_list);
        let (bm, ba) = light(&block_list);
        v.set("skyLightMask", sm);
        v.set("skyLight", sa);
        v.set("blockLightMask", bm);
        v.set("blockLight", ba);
        v.set("emptySkyLightMask", V::Arr(Vec::new()));
        v.set("emptyBlockLightMask", V::Arr(Vec::new()));
        v.set("heightmaps", V::Arr(Vec::new()));
        let id = m.b.id("play", C, "map_chunk")?;
        match m.b.reader("play", C).write_packet("map_chunk", id, &v) {
            Ok(b) => Some(b),
            Err(e) => {
                tracing::warn!("legacy chunk not written: {e:#}");
                None
            }
        }
    }

    fn chunk_117(&mut self, mut v: V, data: &[u8]) -> Option<BytesMut> {
        let m = self.m;
        if matches!(v.get("groundUp"), Some(V::Bool(false))) {
            return None;
        }
        let mask: Vec<u64> = match v.remove("bitMap") {
            Some(V::Arr(a)) => a.iter().filter_map(V::int).map(|x| x as u64).collect(),
            Some(V::Int(i)) => vec![i as u32 as u64],
            _ => Vec::new(),
        };
        let biomes: Vec<i64> = match v.remove("biomes") {
            Some(V::Arr(a)) => a.iter().filter_map(V::int).collect(),
            _ => Vec::new(),
        };
        let biome_count = m.names.get("worldgen/biome").map_or(64, Vec::len);
        let plains = self.biome(-1);
        let mut biomes = biomes;
        if biomes.is_empty() && m.v < 573 {
            let present: usize = mask.iter().map(|w| w.count_ones() as usize).sum();
            let mut skip = R::new(data);
            let mut ok = true;
            for _ in 0..present {
                ok &= (|| -> Result<()> {
                    if m.v >= 477 {
                        skip.i16()?;
                    }
                    read_container_ext(&mut skip, 4096, true, true, m.state_bits_a, |s| s)?;
                    if m.v < 477 {
                        skip.take(if self.skylight { 4096 } else { 2048 })?;
                    }
                    Ok(())
                })()
                .is_ok();
            }
            if ok && skip.remaining() >= 1024 {
                let columns: Vec<i64> = (0..256).filter_map(|_| skip.i32().ok().map(i64::from)).collect();
                biomes = (0..self.sections * 64)
                    .map(|i| {
                        let c = i % 64;
                        let (x, z) = ((c & 3) * 4, ((c >> 2) & 3) * 4);
                        columns.get(z * 16 + x).copied().unwrap_or(1)
                    })
                    .collect();
            }
        }
        let mut r = R::new(data);
        let mut out = BytesMut::new();
        let mut sky: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut block: Vec<(usize, Vec<u8>)> = Vec::new();
        let skylight = self.skylight;
        let converted = (|| -> Result<()> {
            for i in 0..self.sections {
                let present = mask.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1);
                if present {
                    if m.v >= 477 {
                        r.i16()?;
                    }
                    let states = read_container_ext(&mut r, 4096, true, m.v < 735, m.state_bits_a, |s| m.state(s))?;
                    if m.v < 477 {
                        block.push((i + 1, r.take(2048)?.to_vec()));
                        if skylight {
                            sky.push((i + 1, r.take(2048)?.to_vec()));
                        }
                    }
                    let count = states.iter().filter(|s| !m.air.contains(&(**s as i32))).count();
                    out.put_i16(count as i16);
                    write_container(&mut out, &states, 4, 8, m.state_bits);
                } else {
                    out.put_i16(0);
                    out.put_u8(0);
                    write_varint(&mut out, m.air[0]);
                }
                let cells: Vec<u32> = (0..64)
                    .map(|c| biomes.get(i * 64 + c).map_or(plains, |&b| self.biome(b)) as u32)
                    .collect();
                write_container(&mut out, &cells, 1, 3, ceil_log2(biome_count));
            }
            Ok(())
        })();
        if let Err(e) = converted {
            tracing::warn!("1.17 chunk not converted: {e:#}");
            return None;
        }
        v.set("chunkData", V::Bytes(out.to_vec()));
        let entities: Vec<V> = match v.remove("blockEntities") {
            Some(V::Arr(list)) => list
                .into_iter()
                .filter_map(|e| {
                    let V::Nbt(Some(mut tag)) = e else { return None };
                    let int = |k: &str| match nbt_get(&tag, k) {
                        Some(Tag::Int(i)) => Some(i64::from(*i)),
                        _ => None,
                    };
                    let (x, y, z) = (int("x")?, int("y")?, int("z")?);
                    let id = match nbt_get(&tag, "id")? {
                        Tag::String(s) => short(&text::from_mutf8(s)),
                        _ => return None,
                    };
                    let kind = m.b_tables.registry("block_entity_type")?.id(&id)?;
                    fix_block_entity(&mut tag);
                    Some(V::Obj(vec![
                        ("x".into(), V::Int(x & 15)),
                        ("z".into(), V::Int(z & 15)),
                        ("y".into(), V::Int(y)),
                        ("type".into(), V::Int(i64::from(kind))),
                        ("nbtData".into(), V::Nbt(Some(tag))),
                    ]))
                })
                .collect(),
            _ => Vec::new(),
        };
        v.set("blockEntities", V::Arr(entities));
        for k in ["skyLightMask", "blockLightMask", "emptySkyLightMask", "emptyBlockLightMask", "skyLight", "blockLight"] {
            v.set(k, V::Arr(Vec::new()));
        }
        let light = |list: &[(usize, Vec<u8>)]| -> (V, V) {
            let mut mask = 0i64;
            for (i, _) in list {
                mask |= 1 << i;
            }
            let masks = if mask == 0 { Vec::new() } else { vec![V::Int(mask)] };
            let arrays = list
                .iter()
                .map(|(_, a)| V::Arr(a.iter().map(|b| V::Int(i64::from(*b))).collect()))
                .collect();
            (V::Arr(masks), V::Arr(arrays))
        };
        if !block.is_empty() {
            let (mask, arrays) = light(&block);
            v.set("blockLightMask", mask);
            v.set("blockLight", arrays);
        }
        if !sky.is_empty() {
            let (mask, arrays) = light(&sky);
            v.set("skyLightMask", mask);
            v.set("skyLight", arrays);
        }
        let id = m.b.id("play", C, "map_chunk")?;
        m.b.reader("play", C).write_packet("map_chunk", id, &v).ok()
    }

    fn sections_convert(&self, data: &[u8]) -> Result<BytesMut> {
        let m = self.m;
        let mut r = R::new(data);
        let mut out = BytesMut::new();
        let biomes = m.names.get("worldgen/biome").map_or(64, Vec::len);
        for _ in 0..self.sections {
            if r.remaining() == 0 {
                break;
            }
            r.i16()?;
            if m.v >= 775 {
                r.i16()?;
            }
            let prefixed = m.v < 770;
            let states = read_container(&mut r, 4096, prefixed, m.state_bits_a, |s| m.state(s))?;
            let count = states.iter().filter(|s| !m.air.contains(&(**s as i32))).count();
            out.put_i16(count as i16);
            write_container(&mut out, &states, 4, 8, m.state_bits);
            let b = read_container(&mut r, 64, prefixed, self.biome_bits_a(), |b| self.biome(b))?;
            write_container(&mut out, &b, 1, 3, ceil_log2(biomes));
        }
        Ok(out)
    }

    fn convert_back(&self, state: &str, name: &str, body: &[u8], out: &mut Output) {
        let m = self.m;
        if m.raw_back.contains(&(state.to_owned(), name.to_owned())) {
            out.server.extend(self.raw_back(state, name, body));
            return;
        }
        let (name, body_v) = if name == "use_item" && m.a.id(state, S, name).is_none() {
            let v = V::Obj(vec![
                ("location".into(), V::Obj(vec![("x".into(), V::Int(-1)), ("y".into(), V::Int(-1)), ("z".into(), V::Int(-1))])),
                ("direction".into(), V::Int(-1)),
                ("heldItem".into(), V::Obj(vec![("blockId".into(), V::Int(-1))])),
            ]);
            ("block_place", Some(v))
        } else {
            (name, None)
        };
        let Some(id) = m.a.id(state, S, name) else { return };
        if let Some(v) = body_v {
            match m.a.reader(state, S).write_packet(name, id, &v) {
                Ok(b) => out.server.push(b),
                Err(e) => tracing::warn!(packet = %name, "client packet not converted: {e:#}"),
            }
            return;
        }
        let converted = m
            .b
            .reader(state, S)
            .read_packet(name, body, &mut |_, _| {})
            .and_then(|mut v| {
                if v.get("timestamp").is_none() && name.starts_with("chat") {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as i64);
                    v.set("timestamp", V::Int(now));
                }
                if m.v < 107 {
                    if name == "block_place" {
                        for k in ["cursorX", "cursorY", "cursorZ"] {
                            let f = match v.get(k) {
                                Some(V::F32(f)) => f64::from(*f),
                                _ => 0.0,
                            };
                            v.set(k, V::Int((f * 16.0) as i64));
                        }
                        v.set("heldItem", V::Obj(vec![("blockId".into(), V::Int(-1))]));
                    }
                    if name == "client_command" {
                        if let Some(a) = v.get("actionId").cloned() {
                            v.set("payload", a);
                        }
                    }
                }
                if m.v < 47 {
                    if matches!(name, "position" | "position_look") {
                        if let Some(V::F64(y)) = v.get("y").cloned() {
                            v.set("stance", V::F64(y + 1.62));
                        }
                    }
                    if name == "arm_animation" {
                        v.set("entityId", V::Int(self.player_id));
                        v.set("animation", V::Int(1));
                    }
                    if name == "entity_action" {
                        v.set("entityId", V::Int(self.player_id));
                    }
                }
                if m.legacy.is_some() && name == "window_click" {
                    v.set("item", V::Obj(vec![("blockId".into(), V::Int(-1))]));
                }
                if let Some(flags) = v.get("flags").cloned() {
                    if let Some(on) = flags.get("onGround").cloned() {
                        v.set("onGround", on);
                    }
                }
                m.a.reader(state, S).write_packet(name, id, &v)
            });
        match converted {
            Ok(b) => out.server.push(b),
            Err(e) => tracing::warn!(packet = %name, "client packet not converted: {e:#}"),
        }
    }

    fn serverbound(&mut self, id: i32, body: &[u8], out: &mut Output) -> Result<()> {
        let m = self.m;
        if self.client == Phase::Config {
            let name = m.b.name("configuration", S, id).unwrap_or_default().to_owned();
            match name.as_str() {
                "finish_configuration" => {
                    self.client = Phase::Play;
                    out.server.extend(self.raw_back("configuration", &name, body));
                }
                "select_known_packs" => {}
                _ => self.convert_back("configuration", &name, body, out),
            }
            return Ok(());
        }
        let name = m.b.name("play", S, id).unwrap_or_default().to_owned();
        const CONVERT: [&str; 9] = [
            "set_difficulty", "chat_command_signed", "chat_message", "enchant_item", "window_click",
            "entity_action", "set_creative_slot", "player_input", "configuration_acknowledged",
        ];
        const DROP: [&str; 8] = [
            "change_gamemode", "debug_subscription_request", "set_test_block", "test_instance_block_action",
            "custom_click_action", "update_structure_block", "chunk_batch_received_never", "debug_sample_subscription",
        ];
        if DROP.contains(&name.as_str()) || name.is_empty() {
            return Ok(());
        }
        if name.starts_with("chat_") && m.a.id("play", S, &name).is_none() {
            let Some(chat) = m.a.id("play", S, "chat") else { return Ok(()) };
            let mut r = R::new(body);
            let mut text = r.string(32767)?;
            if name != "chat_message" {
                text.insert(0, '/');
            }
            let text: String = text.chars().take(256).collect();
            let mut b = packet(chat);
            write_string(&mut b, &text);
            out.server.push(b);
            return Ok(());
        }
        if name == "use_entity" && m.a.id("play", S, "attack").is_some() {
            let Ok(v) = m.b.reader("play", S).read_packet(&name, body, &mut |_, _| {}) else { return Ok(()) };
            let target = v.get("target").cloned().unwrap_or(V::Int(0));
            let mouse = v.get("mouse").and_then(V::int).unwrap_or(0);
            let (packet_name, value) = if mouse == 1 {
                ("attack", V::Obj(vec![("entityId".into(), target)]))
            } else {
                let f = |k: &str| match v.get(k) {
                    Some(V::F32(x)) => V::F64(f64::from(*x)),
                    _ => V::F64(0.0),
                };
                (
                    "use_entity",
                    V::Obj(vec![
                        ("target".into(), target),
                        ("hand".into(), v.get("hand").cloned().unwrap_or(V::Int(0))),
                        ("location".into(), V::Obj(vec![("x".into(), f("x")), ("y".into(), f("y")), ("z".into(), f("z"))])),
                        ("sneaking".into(), v.get("sneaking").cloned().unwrap_or(V::Bool(false))),
                    ]),
                )
            };
            if let Some(id) = m.a.id("play", S, packet_name) {
                if let Ok(b) = m.a.reader("play", S).write_packet(packet_name, id, &value) {
                    out.server.push(b);
                }
            }
            return Ok(());
        }
        if !CONVERT.contains(&name.as_str()) {
            self.convert_back("play", &name, body, out);
            return Ok(());
        }
        if name == "configuration_acknowledged" {
            self.client = Phase::Config;
            out.server.extend(self.raw_back("play", &name, body));
            return Ok(());
        }
        let ctx = m.b.reader("play", S);
        let mut v = match ctx.read_packet(&name, body, &mut |_, _| {}) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(packet = %name, "1.21.11 packet not readable: {e:#}");
                return Ok(());
            }
        };
        match name.as_str() {
            "window_click" if m.v < 770 => {
                if let Some(V::Arr(slots)) = v.get_mut("changedSlots") {
                    for s in slots.iter_mut() {
                        s.set("item", empty_slot());
                    }
                }
                v.set("cursorItem", empty_slot());
            }
            "set_creative_slot" if m.v < 770 => {
                let item = v.get("item").cloned().unwrap_or_else(empty_slot);
                let count = item.get("itemCount").and_then(V::int).unwrap_or(0);
                let back = item.get("itemId").and_then(V::int).and_then(|i| m.back("item", i));
                v.set(
                    "item",
                    match back {
                        Some(id) if count > 0 => V::Obj(vec![
                            ("itemCount".into(), V::Int(count)),
                            ("itemId".into(), V::Int(id)),
                            ("addedComponentCount".into(), V::Int(0)),
                            ("removedComponentCount".into(), V::Int(0)),
                            ("components".into(), V::Arr(Vec::new())),
                            ("removeComponents".into(), V::Arr(Vec::new())),
                        ]),
                        _ => empty_slot(),
                    },
                );
            }
            "player_input" if m.v < 771 => {
                let shift = matches!(v.get("inputs").and_then(|i| i.get("shift")), Some(V::Bool(true)));
                if shift != self.sneaking {
                    self.sneaking = shift;
                    let action = V::Obj(vec![
                        ("entityId".into(), V::Int(self.player_id)),
                        ("actionId".into(), V::Str(if shift { "start_sneaking" } else { "stop_sneaking" }.into())),
                        ("jumpBoost".into(), V::Int(0)),
                    ]);
                    if let Some(i) = m.a.id("play", S, "entity_action") {
                        if let Ok(b) = m.a.reader("play", S).write_packet("entity_action", i, &action) {
                            out.server.push(b);
                        }
                    }
                }
            }
            _ => {}
        }
        let Some(new_id) = m.a.id("play", S, &name) else { return Ok(()) };
        match m.a.reader("play", S).write_packet(&name, new_id, &v) {
            Ok(b) => out.server.push(b),
            Err(e) => tracing::warn!(packet = %name, "1.21.4 serverbound dropped: {e:#}"),
        }
        Ok(())
    }
}

fn read_container(r: &mut R, size: usize, prefixed: bool, global: u32, map: impl Fn(i64) -> i64) -> Result<Vec<u32>> {
    read_container_ext(r, size, prefixed, false, global, map)
}

fn read_container_ext(
    r: &mut R,
    size: usize,
    prefixed: bool,
    spanning: bool,
    global: u32,
    map: impl Fn(i64) -> i64,
) -> Result<Vec<u32>> {
    let bits = u32::from(r.u8()?);
    let palette = if bits == 0 {
        let v = map(i64::from(r.varint()?)) as u32;
        if prefixed {
            let longs = r.len(4096)?;
            r.take(longs * 8)?;
        }
        return Ok(vec![v; size]);
    } else if bits <= 8 {
        let n = r.len(4096)?;
        let mut p = Vec::with_capacity(n);
        for _ in 0..n {
            p.push(map(i64::from(r.varint()?)) as u32);
        }
        Some(p)
    } else {
        None
    };
    anyhow::ensure!(bits <= 32, "Invalid bits {bits}");
    let bits = if palette.is_none() && !prefixed { global } else { bits };
    let per = (64 / bits) as usize;
    let longs = if prefixed { r.len(4096)? } else { size.div_ceil(per) };
    let raw = r.take(longs * 8)?;
    let words: Vec<u64> = raw.chunks_exact(8).map(|c| u64::from_be_bytes(c.try_into().unwrap_or([0; 8]))).collect();
    if spanning {
        anyhow::ensure!(longs * 64 >= size * bits as usize, "Short container");
    } else {
        anyhow::ensure!(longs * per >= size, "Short container");
    }
    let mask = (1u64 << bits) - 1;
    let mut out = Vec::with_capacity(size);
    for i in 0..size {
        let v = if spanning {
            let bit = i * bits as usize;
            let (w, off) = (bit / 64, (bit % 64) as u32);
            let mut x = words[w] >> off;
            if off + bits > 64 {
                x |= words[w + 1] << (64 - off);
            }
            x & mask
        } else {
            (words[i / per] >> ((i % per) as u32 * bits)) & mask
        };
        out.push(match &palette {
            Some(p) => p.get(v as usize).copied().unwrap_or(0),
            None => map(v as i64) as u32,
        });
    }
    Ok(out)
}

fn write_container(b: &mut BytesMut, values: &[u32], min_bits: u32, max_indirect: u32, global: u32) {
    let mut palette: Vec<u32> = Vec::new();
    let mut seen = HashSet::new();
    for &v in values {
        if seen.insert(v) {
            palette.push(v);
            if palette.len() > 1 << max_indirect {
                break;
            }
        }
    }
    if palette.len() == 1 {
        b.put_u8(0);
        write_varint(b, palette[0] as i32);
        return;
    }
    let (bits, indices): (u32, Vec<u64>) = if palette.len() <= 1 << max_indirect {
        let bits = ceil_log2(palette.len()).max(min_bits);
        b.put_u8(bits as u8);
        write_varint(b, palette.len() as i32);
        for &p in &palette {
            write_varint(b, p as i32);
        }
        let index: HashMap<u32, u64> = palette.iter().enumerate().map(|(i, &p)| (p, i as u64)).collect();
        (bits, values.iter().map(|v| index[v]).collect())
    } else {
        b.put_u8(global as u8);
        (global, values.iter().map(|&v| u64::from(v)).collect())
    };
    let per = (64 / bits) as usize;
    for chunk in indices.chunks(per) {
        let mut word = 0u64;
        for (i, v) in chunk.iter().enumerate() {
            word |= v << (i as u32 * bits);
        }
        b.put_u64(word);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_build() {
        let m = maps(769).unwrap();
        assert_eq!(m.state(1), 1);
        assert!(m.map("item", 1).is_some());
        assert!(m.names.get("worldgen/biome").is_some_and(|b| b.len() > 50));
        assert_eq!(m.heights.get("overworld"), Some(&384));
        let missing = |r: &str| m.statics[r].iter().filter(|&&v| v < 0).count();
        assert_eq!(missing("item"), 0);
        assert_eq!(missing("entity_type"), 0);
        assert_eq!(missing("block"), 0);
    }
    #[test]
    fn click_events() {
        let mut t = Tag::Compound(vec![(
            b"clickEvent".to_vec(),
            Tag::Compound(vec![
                (b"action".to_vec(), text::s("run_command")),
                (b"value".to_vec(), text::s("/spawn")),
            ]),
        )]);
        fix_text(&mut t);
        let Tag::Compound(f) = t else { panic!() };
        assert_eq!(f[0].0, b"click_event");
    }
}

#[cfg(test)]
mod build_all {
    #[test]
    fn every_protocol_builds() {
        for v in 755..=773 {
            let t = std::time::Instant::now();
            let r = super::maps(v);
            println!("{v}: {:?} {:?}", r.as_ref().err(), t.elapsed());
        }
    }
}
