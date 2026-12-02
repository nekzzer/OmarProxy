use anyhow::{bail, ensure, Context, Result};
use bytes::Buf;
use pumbo_protocol::ProtocolVersion;
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{Arc, Mutex, OnceLock, RwLock, Weak},
};

pub type Aabb = [f64; 6];

pub const FLUID_WATER: u8 = 1;
pub const FLUID_LAVA: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Inside {
    #[default]
    None,
    Cobweb,
    BerryBush,
    PowderSnow,
    Honey,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShapeRule {
    #[default]
    Normal,
    Scaffolding {
        unstable_bottom: bool,
    },
    PowderSnow,
}

#[derive(Clone, Copy)]
pub struct BlockMotion {
    pub fluid: u8,
    pub fluid_height: f32,
    pub falling_fluid: bool,
    pub bubble_column: i8,
    pub blocks_motion: bool,
    pub ice_face: bool,
    pub friction: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    pub bounce: f32,
    pub climbable: bool,
    pub high_support: bool,
    pub ignores_speed_below: bool,
    pub inside: Inside,
    pub shape_rule: ShapeRule,
}

impl Default for BlockMotion {
    fn default() -> Self {
        Self {
            fluid: 0,
            fluid_height: 0.0,
            falling_fluid: false,
            bubble_column: 0,
            blocks_motion: false,
            ice_face: false,
            friction: 0.6,
            speed_factor: 1.0,
            jump_factor: 1.0,
            bounce: 0.0,
            climbable: false,
            high_support: false,
            ignores_speed_below: false,
            inside: Inside::None,
            shape_rule: ShapeRule::Normal,
        }
    }
}

pub struct Collision {
    shapes: Vec<Vec<Aabb>>,
    state_shape: Vec<u16>,
    motion: Vec<BlockMotion>,
}

const DATA: &str = include_str!("../../data/bot_collision.txt");

type Parsed = (Vec<Vec<Aabb>>, HashMap<&'static str, Vec<u16>>);

fn parse_data() -> Result<Parsed> {
    let mut shapes = vec![Vec::new()];
    let mut blocks = HashMap::new();
    for line in DATA.lines() {
        let mut parts = line.split_ascii_whitespace();
        match parts.next() {
            Some("S") => {
                let id: usize = parts.next().context("shape id")?.parse()?;
                let nums = parts
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()?;
                ensure!(id == shapes.len() && nums.len() % 6 == 0, "bad shape line");
                shapes.push(
                    nums.chunks(6)
                        .map(|c| [c[0], c[1], c[2], c[3], c[4], c[5]])
                        .collect(),
                );
            }
            Some("B") => {
                let name = parts.next().context("block name")?;
                let mut ids = Vec::new();
                for run in parts {
                    let (id, n) = run.split_once('*').unwrap_or((run, "1"));
                    let id: u16 = id.parse()?;
                    ensure!((id as usize) < shapes.len(), "unknown shape {id}");
                    ids.extend(std::iter::repeat_n(id, n.parse()?));
                }
                blocks.insert(name, ids);
            }
            _ => {}
        }
    }
    Ok((shapes, blocks))
}

fn block_motion(name: &str) -> BlockMotion {
    let mut motion = BlockMotion::default();
    motion.fluid = match name {
        "water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => {
            FLUID_WATER
        }
        "lava" => FLUID_LAVA,
        _ => 0,
    };
    motion.ignores_speed_below = matches!(name, "water" | "bubble_column");
    motion.ice_face = matches!(name, "ice" | "frosted_ice");
    motion.climbable = matches!(
        name,
        "ladder"
            | "vine"
            | "scaffolding"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "cave_vines"
            | "cave_vines_plant"
    );
    motion.high_support = name.ends_with("_wall") || name.ends_with("_fence_gate");
    motion.inside = match name {
        "cobweb" => Inside::Cobweb,
        "sweet_berry_bush" => Inside::BerryBush,
        "powder_snow" => Inside::PowderSnow,
        "honey_block" => Inside::Honey,
        _ => Inside::None,
    };
    motion.shape_rule = match name {
        "scaffolding" => ShapeRule::Scaffolding {
            unstable_bottom: false,
        },
        "powder_snow" => ShapeRule::PowderSnow,
        _ => ShapeRule::Normal,
    };
    match name {
        "ice" | "packed_ice" | "frosted_ice" => motion.friction = 0.98,
        "blue_ice" => motion.friction = 0.989,
        "slime_block" => {
            motion.friction = 0.8;
            motion.bounce = 1.0;
        }
        "honey_block" => {
            motion.speed_factor = 0.4;
            motion.jump_factor = 0.5;
        }
        "soul_sand" => motion.speed_factor = 0.4,
        _ if name.ends_with("_bed") => motion.bounce = 0.66,
        _ => {}
    }
    motion
}

impl Collision {
    fn build(protocol: i32) -> Result<Self> {
        let (shapes, blocks) = parse_data()?;
        let full = shapes
            .iter()
            .position(|s| s.as_slice() == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]])
            .context("no full cube shape")? as u16;
        let tables = pumbo_data::tables(ProtocolVersion(protocol))?;
        let total = tables.block_state_count() as usize;
        let mut state_shape = vec![full; total];
        let mut motion = vec![BlockMotion::default(); total];
        for block in &tables.blocks {
            let name = pumbo_data::short_name(&block.name);
            let count = block.state_count();
            let ids = blocks.get(name);
            let base_motion = block_motion(name);
            let waterlogged = block
                .properties
                .iter()
                .position(|p| p.name == "waterlogged");
            let level = if matches!(name, "water" | "lava") {
                block.properties.iter().position(|p| p.name == "level")
            } else {
                None
            };
            let drag = if name == "bubble_column" {
                block.properties.iter().position(|p| p.name == "drag")
            } else {
                None
            };
            let scaffold = if name == "scaffolding" {
                let find = |n: &str| block.properties.iter().position(|p| p.name == n);
                find("bottom").zip(find("distance"))
            } else {
                None
            };
            for offset in 0..count {
                let Some(slot) = state_shape.get_mut((block.first_state + offset) as usize) else {
                    continue;
                };
                *slot = match ids {
                    Some(ids) if ids.len() == count as usize => ids[offset as usize],
                    Some(ids) => ids.first().copied().unwrap_or(full),
                    None => full,
                };
                let mut block_motion = base_motion;
                block_motion.blocks_motion = !shapes[*slot as usize].is_empty()
                    && !matches!(name, "cobweb" | "bamboo_sapling");
                let properties = if waterlogged.is_some()
                    || level.is_some()
                    || drag.is_some()
                    || scaffold.is_some()
                {
                    block.state_values(offset)
                } else {
                    None
                };
                if let Some(values) = properties {
                    if waterlogged.is_some_and(|i| values[i] == "true") {
                        block_motion.fluid = FLUID_WATER;
                    }
                    if let Some(level) = level.and_then(|i| values[i].parse::<u8>().ok()) {
                        let amount = if (1..8).contains(&level) {
                            8 - level
                        } else {
                            8
                        };
                        block_motion.fluid_height = f32::from(amount) / 9.0;
                        block_motion.falling_fluid = level >= 8;
                    }
                    if let Some(i) = drag {
                        block_motion.bubble_column = if values[i] == "true" { -1 } else { 1 };
                    }
                    if let Some((bottom, distance)) = scaffold {
                        block_motion.shape_rule = ShapeRule::Scaffolding {
                            unstable_bottom: values[bottom] == "true" && values[distance] != "0",
                        };
                    }
                }
                if block_motion.fluid != 0 && block_motion.fluid_height == 0.0 {
                    block_motion.fluid_height = 8.0 / 9.0;
                }
                motion[(block.first_state + offset) as usize] = block_motion;
            }
        }
        Ok(Self {
            shapes,
            state_shape,
            motion,
        })
    }

    pub fn get(protocol: i32) -> Result<&'static Self> {
        static C774: OnceLock<Collision> = OnceLock::new();
        static C777: OnceLock<Collision> = OnceLock::new();
        let cell = match protocol {
            774 => &C774,
            777 => &C777,
            _ => bail!("no collision data for protocol {protocol}"),
        };
        if let Some(c) = cell.get() {
            return Ok(c);
        }
        let built = Self::build(protocol)?;
        Ok(cell.get_or_init(|| built))
    }

    pub fn boxes(&self, state: u32) -> &[Aabb] {
        let id = self.state_shape.get(state as usize).copied().unwrap_or(0);
        &self.shapes[id as usize]
    }

    pub fn motion(&self, state: u32) -> BlockMotion {
        self.motion.get(state as usize).copied().unwrap_or_default()
    }

    pub fn global_bits(&self) -> u8 {
        bits_for(self.state_shape.len())
    }
}

fn bits_for(n: usize) -> u8 {
    (usize::BITS - n.saturating_sub(1).leading_zeros()).max(1) as u8
}

#[derive(Clone)]
pub enum Section {
    Single(u32),
    Paletted {
        bits: u8,
        palette: Vec<u32>,
        data: Box<[u64]>,
    },
    Direct {
        bits: u8,
        data: Box<[u64]>,
    },
}

fn unpack(data: &[u64], bits: u8, index: usize) -> u32 {
    let per = 64 / bits as usize;
    let word = data.get(index / per).copied().unwrap_or(0);
    ((word >> ((index % per) * bits as usize)) & ((1u64 << bits) - 1)) as u32
}

fn pack(values: &[u32], bits: u8) -> Box<[u64]> {
    let per = 64 / bits as usize;
    let mut out = vec![0u64; values.len().div_ceil(per)];
    for (i, v) in values.iter().enumerate() {
        out[i / per] |= (u64::from(*v) & ((1u64 << bits) - 1)) << ((i % per) * bits as usize);
    }
    out.into_boxed_slice()
}

impl Section {
    pub fn get(&self, index: usize) -> u32 {
        match self {
            Self::Single(s) => *s,
            Self::Paletted {
                bits,
                palette,
                data,
            } => palette
                .get(unpack(data, *bits, index) as usize)
                .copied()
                .unwrap_or(0),
            Self::Direct { bits, data } => unpack(data, *bits, index),
        }
    }

    fn decode(&self) -> Vec<u32> {
        (0..4096).map(|i| self.get(i)).collect()
    }

    fn encode(states: &[u32], global_bits: u8) -> Self {
        let mut palette: Vec<u32> = Vec::new();
        for s in states {
            if !palette.contains(s) {
                palette.push(*s);
                if palette.len() > 256 {
                    break;
                }
            }
        }
        if palette.len() == 1 {
            return Self::Single(palette[0]);
        }
        if palette.len() <= 256 {
            let bits = bits_for(palette.len()).max(4);
            let indices: Vec<u32> = states
                .iter()
                .map(|s| palette.iter().position(|p| p == s).unwrap_or(0) as u32)
                .collect();
            return Self::Paletted {
                bits,
                data: pack(&indices, bits),
                palette,
            };
        }
        Self::Direct {
            bits: global_bits,
            data: pack(states, global_bits),
        }
    }

    pub fn apply(&mut self, changes: &[(usize, u32)], global_bits: u8) {
        if changes.iter().all(|&(i, s)| i >= 4096 || self.get(i) == s) {
            return;
        }
        let mut states = self.decode();
        for &(i, s) in changes {
            if let Some(slot) = states.get_mut(i) {
                *slot = s;
            }
        }
        *self = Self::encode(&states, global_bits);
    }
}

fn get_var_int(c: &mut Cursor<&[u8]>) -> Result<i32> {
    crate::protocol::read_varint(c)
}

fn container(c: &mut Cursor<&[u8]>, blocks: bool) -> Result<Option<Section>> {
    ensure!(c.has_remaining(), "truncated container");
    let bits = c.get_u8();
    let entries = if blocks { 4096 } else { 64 };
    if bits == 0 {
        let id = get_var_int(c)?;
        return Ok(blocks.then_some(Section::Single(id as u32)));
    }
    ensure!(bits <= 32, "container bits {bits}");
    let indirect = bits <= if blocks { 8 } else { 3 };
    let mut palette = Vec::new();
    let mut storage_bits = bits;
    if indirect {
        let n = get_var_int(c)?;
        ensure!((0..=256).contains(&n), "palette size {n}");
        for _ in 0..n {
            palette.push(get_var_int(c)? as u32);
        }
        if blocks {
            storage_bits = bits.max(4);
        }
    }
    let longs = (entries as usize).div_ceil(64 / storage_bits as usize);
    ensure!(c.remaining() >= longs * 8, "truncated container data");
    if !blocks {
        c.advance(longs * 8);
        return Ok(None);
    }
    let data: Box<[u64]> = (0..longs).map(|_| c.get_u64()).collect();
    Ok(Some(if indirect {
        Section::Paletted {
            bits: storage_bits,
            palette,
            data,
        }
    } else {
        Section::Direct {
            bits: storage_bits,
            data,
        }
    }))
}

pub fn parse_sections(data: &[u8], protocol: i32) -> Result<Vec<Section>> {
    let mut c = Cursor::new(data);
    let mut out = Vec::new();
    while c.has_remaining() {
        ensure!(out.len() < 256, "too many sections");
        ensure!(c.remaining() >= 2, "truncated section");
        c.get_i16();
        if protocol >= 775 {
            ensure!(c.remaining() >= 2, "truncated section");
            c.get_i16();
        }
        let blocks = container(&mut c, true)?.context("block container")?;
        container(&mut c, false)?;
        out.push(blocks);
    }
    Ok(out)
}

pub struct Chunk {
    min_y: i32,
    sections: Vec<Section>,
    holders: u32,
}

pub struct World {
    chunks: RwLock<HashMap<(i32, i32), Chunk>>,
    global_bits: u8,
}

pub enum BlockAt {
    Unloaded,
    State(u32),
}

static WORLDS: OnceLock<Mutex<HashMap<String, Weak<World>>>> = OnceLock::new();

impl World {
    pub fn total_chunks() -> usize {
        let Some(map) = WORLDS.get() else {
            return 0;
        };
        let worlds: Vec<_> = map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        worlds.iter().map(|w| w.chunk_count()).sum()
    }

    pub fn shared(key: String, global_bits: u8) -> Arc<World> {
        let mut map = WORLDS
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.retain(|_, w| w.strong_count() > 0);
        if let Some(w) = map.get(&key).and_then(Weak::upgrade) {
            return w;
        }
        let w = Arc::new(World {
            chunks: RwLock::new(HashMap::new()),
            global_bits,
        });
        map.insert(key, Arc::downgrade(&w));
        w
    }

    pub fn hold_existing(&self, pos: (i32, i32)) -> bool {
        let mut chunks = self.chunks.write().unwrap_or_else(|e| e.into_inner());
        match chunks.get_mut(&pos) {
            Some(c) => {
                c.holders += 1;
                true
            }
            None => false,
        }
    }

    pub fn insert(&self, pos: (i32, i32), sections: Vec<Section>, new_holder: bool) {
        let min_y = if sections.len() >= 24 { -64 } else { 0 };
        let mut chunks = self.chunks.write().unwrap_or_else(|e| e.into_inner());
        let holders = chunks.get(&pos).map_or(0, |c| c.holders) + u32::from(new_holder);
        let holders = holders.max(1);
        chunks.insert(
            pos,
            Chunk {
                min_y,
                sections,
                holders,
            },
        );
    }

    pub fn release(&self, pos: (i32, i32)) {
        let mut chunks = self.chunks.write().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = chunks.get_mut(&pos) {
            c.holders = c.holders.saturating_sub(1);
            if c.holders == 0 {
                chunks.remove(&pos);
            }
        }
    }

    pub fn is_loaded(&self, x: i32, z: i32) -> bool {
        self.chunks
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&(x >> 4, z >> 4))
    }

    pub fn block_state(&self, p: [i32; 3]) -> Option<u32> {
        let mut state = None;
        self.for_blocks(p, p, |_, _, _, at| {
            if let BlockAt::State(id) = at {
                state = Some(id);
            }
        });
        state
    }

    pub fn set_blocks(&self, sx: i32, sy: i32, sz: i32, changes: &[(usize, u32)]) {
        let mut chunks = self.chunks.write().unwrap_or_else(|e| e.into_inner());
        let Some(chunk) = chunks.get_mut(&(sx, sz)) else {
            return;
        };
        let i = sy - (chunk.min_y >> 4);
        if let Some(section) = usize::try_from(i)
            .ok()
            .and_then(|i| chunk.sections.get_mut(i))
        {
            section.apply(changes, self.global_bits);
        }
    }

    pub fn for_blocks(
        &self,
        min: [i32; 3],
        max: [i32; 3],
        mut f: impl FnMut(i32, i32, i32, BlockAt),
    ) {
        let chunks = self.chunks.read().unwrap_or_else(|e| e.into_inner());
        for x in min[0]..=max[0] {
            for z in min[2]..=max[2] {
                let chunk = chunks.get(&(x >> 4, z >> 4));
                for y in min[1]..=max[1] {
                    let at = match chunk {
                        None => BlockAt::Unloaded,
                        Some(c) => {
                            let s = (y - c.min_y) >> 4;
                            let state = usize::try_from(s)
                                .ok()
                                .and_then(|s| c.sections.get(s))
                                .map_or(0, |sec| {
                                    let (lx, ly, lz) =
                                        ((x & 15) as usize, (y & 15) as usize, (z & 15) as usize);
                                    sec.get((ly * 16 + lz) * 16 + lx)
                                });
                            BlockAt::State(state)
                        }
                    };
                    f(x, y, z, at);
                }
            }
        }
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.read().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collision_tables_load() {
        for p in [774, 777] {
            let c = Collision::get(p).unwrap();
            let t = pumbo_data::tables(ProtocolVersion(p)).unwrap();
            let stone = t.block("minecraft:stone").unwrap().default_state();
            let air = t.block("minecraft:air").unwrap().default_state();
            let water = t.block("minecraft:water").unwrap().default_state();
            assert_eq!(c.boxes(stone), [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
            assert!(c.boxes(air).is_empty());
            assert!(c.boxes(water).is_empty());
            assert_eq!(c.motion(water).fluid, FLUID_WATER);
            let slab = t
                .block_state(
                    "minecraft:oak_slab",
                    &[("type", "bottom"), ("waterlogged", "true")],
                )
                .unwrap();
            assert_eq!(c.boxes(slab), [[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]);
            assert_eq!(c.motion(slab).fluid, FLUID_WATER);
        }
        let t = pumbo_data::tables(ProtocolVersion(777)).unwrap();
        let slab = t
            .block_state(
                "minecraft:sulfur_slab",
                &[("type", "top"), ("waterlogged", "false")],
            )
            .unwrap();
        assert_eq!(
            Collision::get(777).unwrap().boxes(slab),
            [[0.0, 0.5, 0.0, 1.0, 1.0, 1.0]]
        );
    }

    #[test]
    fn section_round_trip() {
        let mut s = Section::Single(1);
        s.apply(&[(0, 5), (4095, 7)], 15);
        assert_eq!((s.get(0), s.get(1), s.get(4095)), (5, 1, 7));
        let states: Vec<u32> = (0..4096).map(|i| i % 300).collect();
        let mut d = Section::encode(&states, 15);
        assert!(matches!(d, Section::Direct { .. }));
        d.apply(&[(10, 29999)], 15);
        assert_eq!((d.get(10), d.get(299)), (29999, 299));
        let mut back: Vec<(usize, u32)> = (0..4096).map(|i| (i, 2)).collect();
        back[3].1 = 3;
        d.apply(&back, 15);
        assert!(matches!(d, Section::Paletted { bits: 4, .. }));
        assert_eq!(d.get(3), 3);
    }

    #[test]
    fn parses_wire_sections() {
        let one = [0x10, 0x00, 0, 1, 0, 0];
        let mut data = Vec::new();
        for _ in 0..24 {
            data.extend_from_slice(&one);
        }
        let s = parse_sections(&data, 774).unwrap();
        assert_eq!(s.len(), 24);
        assert_eq!(s[3].get(77), 1);

        let mut d = vec![0x00, 0x01, 0, 0, 4, 2, 0, 9];
        let mut longs = vec![0u64; 256];
        longs[0] = 0x10;
        for l in longs {
            d.extend_from_slice(&l.to_be_bytes());
        }
        d.extend_from_slice(&[0, 0]);
        let s = parse_sections(&d, 777).unwrap();
        assert_eq!((s[0].get(0), s[0].get(1), s[0].get(2)), (0, 9, 0));
    }
}
