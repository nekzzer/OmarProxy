use crate::protocol::*;
use anyhow::{bail, ensure, Context, Result};
use bytes::{BufMut, BytesMut};
use std::collections::{HashSet, VecDeque};
use std::io::Cursor;

pub const PACKET_ID: i32 = 0x10;

pub const REGISTRY_DATA_ID: i32 = 0x07;

pub const MAX_NODES: usize = 100_000;

const MAX_STRING_CHARS: usize = 32_767;
const MAX_REGISTRIES: usize = 1_024;
const MAX_LOGGED: usize = 16;

const TYPE_MASK: u8 = 0x03;
const TYPE_ROOT: u8 = 0;
const TYPE_LITERAL: u8 = 1;
const TYPE_ARGUMENT: u8 = 2;
const FLAG_EXECUTABLE: u8 = 0x04;
const FLAG_REDIRECT: u8 = 0x08;
const FLAG_SUGGESTIONS: u8 = 0x10;
const FLAG_RESTRICTED: u8 = 0x20;
const KNOWN_FLAGS: u8 = 0x3f;

const PARSERS: [&str; 57] = [
    "brigadier:bool",
    "brigadier:float",
    "brigadier:double",
    "brigadier:integer",
    "brigadier:long",
    "brigadier:string",
    "minecraft:entity",
    "minecraft:game_profile",
    "minecraft:block_pos",
    "minecraft:column_pos",
    "minecraft:vec3",
    "minecraft:vec2",
    "minecraft:block_state",
    "minecraft:block_predicate",
    "minecraft:item_stack",
    "minecraft:item_predicate",
    "minecraft:color",
    "minecraft:hex_color",
    "minecraft:component",
    "minecraft:style",
    "minecraft:message",
    "minecraft:nbt_compound_tag",
    "minecraft:nbt_tag",
    "minecraft:nbt_path",
    "minecraft:objective",
    "minecraft:objective_criteria",
    "minecraft:operation",
    "minecraft:particle",
    "minecraft:angle",
    "minecraft:rotation",
    "minecraft:scoreboard_slot",
    "minecraft:score_holder",
    "minecraft:swizzle",
    "minecraft:team",
    "minecraft:item_slot",
    "minecraft:item_slots",
    "minecraft:resource_location",
    "minecraft:function",
    "minecraft:entity_anchor",
    "minecraft:int_range",
    "minecraft:float_range",
    "minecraft:dimension",
    "minecraft:gamemode",
    "minecraft:time",
    "minecraft:resource_or_tag",
    "minecraft:resource_or_tag_key",
    "minecraft:resource",
    "minecraft:resource_key",
    "minecraft:resource_selector",
    "minecraft:template_mirror",
    "minecraft:template_rotation",
    "minecraft:heightmap",
    "minecraft:loot_table",
    "minecraft:loot_predicate",
    "minecraft:loot_modifier",
    "minecraft:dialog",
    "minecraft:uuid",
];
const STRING_PARSER: i32 = 5;

const REGISTRY_LOOKUP: [&str; 3] = [
    "minecraft:resource_or_tag",
    "minecraft:resource",
    "minecraft:resource_selector",
];
const ASK_SERVER: &str = "minecraft:ask_server";

const STATIC_REGISTRIES: [&str; 95] = [
    "activity",
    "attribute",
    "attribute_type",
    "block",
    "block_entity_type",
    "block_predicate_type",
    "block_type",
    "chunk_status",
    "command_argument_type",
    "consume_effect_type",
    "creative_mode_tab",
    "custom_stat",
    "data_component_predicate_type",
    "data_component_type",
    "debug_subscription",
    "decorated_pot_pattern",
    "dialog_action_type",
    "dialog_body_type",
    "dialog_type",
    "enchantment_effect_component_type",
    "enchantment_entity_effect_type",
    "enchantment_level_based_value_type",
    "enchantment_location_based_effect_type",
    "enchantment_provider_type",
    "enchantment_value_effect_type",
    "entity_sub_predicate_type",
    "entity_type",
    "environment_attribute",
    "float_provider_type",
    "fluid",
    "game_event",
    "game_rule",
    "height_provider_type",
    "incoming_rpc_methods",
    "input_control_type",
    "int_provider_type",
    "item",
    "loot_condition_type",
    "loot_function_type",
    "loot_nbt_provider_type",
    "loot_number_provider_type",
    "loot_pool_entry_type",
    "loot_score_provider_type",
    "map_decoration_type",
    "memory_module_type",
    "menu",
    "mob_effect",
    "number_format_type",
    "outgoing_rpc_methods",
    "particle_type",
    "permission_check_type",
    "permission_type",
    "point_of_interest_type",
    "pos_rule_test",
    "position_source_type",
    "potion",
    "recipe_book_category",
    "recipe_display",
    "recipe_serializer",
    "recipe_type",
    "rule_block_entity_modifier",
    "rule_test",
    "sensor_type",
    "slot_display",
    "slot_source_type",
    "sound_event",
    "spawn_condition_type",
    "stat_type",
    "test_environment_definition_type",
    "test_function",
    "test_instance_type",
    "ticket_type",
    "trigger_type",
    "villager_profession",
    "villager_type",
    "worldgen/biome_source",
    "worldgen/block_state_provider_type",
    "worldgen/carver",
    "worldgen/chunk_generator",
    "worldgen/density_function_type",
    "worldgen/feature",
    "worldgen/feature_size_type",
    "worldgen/foliage_placer_type",
    "worldgen/material_condition",
    "worldgen/material_rule",
    "worldgen/placement_modifier_type",
    "worldgen/pool_alias_binding",
    "worldgen/root_placer_type",
    "worldgen/structure_piece",
    "worldgen/structure_placement",
    "worldgen/structure_pool_element",
    "worldgen/structure_processor",
    "worldgen/structure_type",
    "worldgen/tree_decorator_type",
    "worldgen/trunk_placer_type",
];

pub const PROXY_COMMANDS: [&str; 10] = [
    "omar", "online", "ping", "connect", "version", "bots", "settings", "plan", "plans", "help",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringKind {
    Word = 0,
    Phrase = 1,
    Greedy = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Props {
    None,
    Float { min: Option<u32>, max: Option<u32> },
    Double { min: Option<u64>, max: Option<u64> },
    Int { min: Option<i32>, max: Option<i32> },
    Long { min: Option<i64>, max: Option<i64> },
    String(StringKind),

    Flags(u8),
    Time { min: i32 },
    Registry(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parser {
    pub id: i32,
    pub props: Props,
}

impl Parser {
    pub fn name(&self) -> &'static str {
        PARSERS[self.id as usize]
    }
    fn string(kind: StringKind) -> Self {
        Self {
            id: STRING_PARSER,
            props: Props::String(kind),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Root,
    Literal(String),
    Argument {
        name: String,
        parser: Parser,
        suggestions: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    pub executable: bool,
    pub restricted: bool,
    pub children: Vec<usize>,
    pub redirect: Option<usize>,
}

impl Node {
    fn name(&self) -> Option<&str> {
        match &self.kind {
            Kind::Root => None,
            Kind::Literal(n) | Kind::Argument { name: n, .. } => Some(n),
        }
    }
    fn literal(name: &str, executable: bool, children: Vec<usize>) -> Self {
        Self {
            kind: Kind::Literal(name.into()),
            executable,
            restricted: false,
            children,
            redirect: None,
        }
    }
    fn argument(name: &str, parser: Parser) -> Self {
        Self {
            kind: Kind::Argument {
                name: name.into(),
                parser,
                suggestions: None,
            },
            executable: true,
            restricted: false,
            children: Vec::new(),
            redirect: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub root: usize,
}

#[derive(Debug, Default)]
pub struct Report {
    pub nodes_in: usize,
    pub nodes_out: usize,

    pub converted: Vec<(String, String)>,

    pub pruned: Vec<(String, String)>,

    pub cascaded: usize,

    pub conflicts: Vec<String>,
}

impl Report {
    pub fn changed(&self) -> bool {
        !self.converted.is_empty() || !self.pruned.is_empty() || !self.conflicts.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ClientRegistries {
    synced: HashSet<String>,
}

fn full_name(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    }
}

impl ClientRegistries {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.synced.clear();
    }
    pub fn insert(&mut self, name: &str) -> Result<()> {
        ensure!(
            self.synced.len() < MAX_REGISTRIES || self.synced.contains(&full_name(name)),
            "Too many registries"
        );
        validate_identifier(name)?;
        self.synced.insert(full_name(name));
        Ok(())
    }

    pub fn observe(&mut self, packet: &[u8]) -> Result<()> {
        let mut c = Cursor::new(packet);
        ensure!(
            read_varint(&mut c)? == REGISTRY_DATA_ID,
            "Not registry_data"
        );
        let name = read_utf(&mut c)?;
        self.insert(&name)
    }
    pub fn contains(&self, registry: &str) -> bool {
        let name = full_name(registry);
        let short = name.strip_prefix("minecraft:");
        short.is_some_and(|s| STATIC_REGISTRIES.contains(&s)) || self.synced.contains(&name)
    }
    pub fn synced_len(&self) -> usize {
        self.synced.len()
    }
}

fn read_utf(c: &mut Cursor<&[u8]>) -> Result<String> {
    let s = read_string(c, MAX_STRING_CHARS * 3)?;
    ensure!(
        s.chars().count() <= MAX_STRING_CHARS,
        "String longer than 32767 characters"
    );
    Ok(s)
}

fn validate_identifier(s: &str) -> Result<()> {
    let (namespace, path) = s.split_once(':').unwrap_or(("minecraft", s));
    ensure!(
        namespace
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
            && path
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/')),
        "Invalid identifier {s:?}"
    );
    Ok(())
}

fn read_identifier(c: &mut Cursor<&[u8]>) -> Result<String> {
    let s = read_utf(c)?;
    validate_identifier(&s)?;
    Ok(s)
}

fn take<const N: usize>(c: &mut Cursor<&[u8]>) -> Result<[u8; N]> {
    let pos = c.position() as usize;
    let data = *c.get_ref();
    ensure!(data.len().saturating_sub(pos) >= N, "Truncated properties");
    c.set_position((pos + N) as u64);
    Ok(data[pos..pos + N].try_into()?)
}

fn read_index(c: &mut Cursor<&[u8]>, count: usize) -> Result<usize> {
    let i = read_varint(c)?;
    ensure!(
        i >= 0 && (i as usize) < count,
        "Node index {i} out of range"
    );
    Ok(i as usize)
}

fn read_bounds<const N: usize, T>(
    c: &mut Cursor<&[u8]>,
    conv: fn([u8; N]) -> T,
) -> Result<(Option<T>, Option<T>)> {
    let flags = take::<1>(c)?[0];
    ensure!(flags & !3 == 0, "Invalid number flags {flags:#x}");
    let min = if flags & 1 != 0 {
        Some(conv(take(c)?))
    } else {
        None
    };
    let max = if flags & 2 != 0 {
        Some(conv(take(c)?))
    } else {
        None
    };
    Ok((min, max))
}

fn read_props(c: &mut Cursor<&[u8]>, name: &str) -> Result<Props> {
    Ok(match name {
        "brigadier:float" => {
            let (min, max) = read_bounds(c, u32::from_be_bytes)?;
            Props::Float { min, max }
        }
        "brigadier:double" => {
            let (min, max) = read_bounds(c, u64::from_be_bytes)?;
            Props::Double { min, max }
        }
        "brigadier:integer" => {
            let (min, max) = read_bounds(c, i32::from_be_bytes)?;
            Props::Int { min, max }
        }
        "brigadier:long" => {
            let (min, max) = read_bounds(c, i64::from_be_bytes)?;
            Props::Long { min, max }
        }
        "brigadier:string" => Props::String(match read_varint(c)? {
            0 => StringKind::Word,
            1 => StringKind::Phrase,
            2 => StringKind::Greedy,
            k => bail!("Invalid string kind {k}"),
        }),
        "minecraft:entity" => {
            let f = take::<1>(c)?[0];
            ensure!(f & !3 == 0, "Invalid entity flags {f:#x}");
            Props::Flags(f)
        }
        "minecraft:score_holder" => {
            let f = take::<1>(c)?[0];
            ensure!(f & !1 == 0, "Invalid score holder flags {f:#x}");
            Props::Flags(f)
        }
        "minecraft:time" => Props::Time {
            min: i32::from_be_bytes(take(c)?),
        },
        "minecraft:resource_or_tag"
        | "minecraft:resource_or_tag_key"
        | "minecraft:resource"
        | "minecraft:resource_key"
        | "minecraft:resource_selector" => Props::Registry(read_identifier(c)?),
        _ => Props::None,
    })
}

fn read_node(c: &mut Cursor<&[u8]>, count: usize) -> Result<Node> {
    let flags = take::<1>(c)?[0];
    ensure!(flags & !KNOWN_FLAGS == 0, "Unknown node flags {flags:#x}");
    let kind = flags & TYPE_MASK;
    ensure!(kind != 3, "Invalid node type");
    let n = read_varint(c)?;
    let remaining = c.get_ref().len().saturating_sub(c.position() as usize);
    ensure!(
        n >= 0 && (n as usize) <= count && (n as usize) <= remaining,
        "Invalid child count {n}"
    );
    let mut children = Vec::with_capacity(n as usize);
    for _ in 0..n {
        children.push(read_index(c, count)?);
    }
    let redirect = if flags & FLAG_REDIRECT != 0 {
        Some(read_index(c, count)?)
    } else {
        None
    };
    ensure!(
        kind == TYPE_ARGUMENT || flags & FLAG_SUGGESTIONS == 0,
        "Suggestions flag on a non-argument node"
    );
    let kind = match kind {
        TYPE_ROOT => Kind::Root,
        TYPE_LITERAL => Kind::Literal(read_utf(c)?),
        _ => {
            let name = read_utf(c)?;
            let id = read_varint(c)?;
            let parser = usize::try_from(id)
                .ok()
                .and_then(|i| PARSERS.get(i))
                .with_context(|| format!("Unknown parser ID {id}"))?;
            let props = read_props(c, parser)?;
            let suggestions = if flags & FLAG_SUGGESTIONS != 0 {
                Some(read_identifier(c)?)
            } else {
                None
            };
            Kind::Argument {
                name,
                parser: Parser { id, props },
                suggestions,
            }
        }
    };
    Ok(Node {
        kind,
        executable: flags & FLAG_EXECUTABLE != 0,
        restricted: flags & FLAG_RESTRICTED != 0,
        children,
        redirect,
    })
}

pub fn parse(p: &[u8]) -> Result<Tree> {
    let mut c = Cursor::new(p);
    ensure!(read_varint(&mut c)? == PACKET_ID, "Not a commands packet");
    let count = read_varint(&mut c)?;
    let remaining = p.len().saturating_sub(c.position() as usize);

    ensure!(
        count > 0 && (count as usize) <= MAX_NODES && (count as usize) <= remaining / 2,
        "Invalid node count {count}"
    );
    let count = count as usize;
    let mut nodes = Vec::with_capacity(count);
    for i in 0..count {
        nodes.push(read_node(&mut c, count).with_context(|| format!("Node {i}"))?);
    }
    let root = read_index(&mut c, count)?;
    ensure!(
        c.position() as usize == p.len(),
        "Trailing bytes after commands"
    );
    let tree = Tree { nodes, root };
    tree.validate()?;
    Ok(tree)
}

impl Tree {
    pub fn validate(&self) -> Result<()> {
        let n = self.nodes.len();
        ensure!(n > 0 && n <= MAX_NODES, "Invalid node count");
        ensure!(self.root < n, "Root index out of range");
        for (i, node) in self.nodes.iter().enumerate() {
            ensure!(
                node.children.iter().all(|&c| c < n) && node.redirect.is_none_or(|r| r < n),
                "Node {i}: index out of range"
            );
            let is_root = matches!(node.kind, Kind::Root);
            ensure!(is_root == (i == self.root), "Node {i}: misplaced root node");
            ensure!(
                !is_root || (node.redirect.is_none() && !node.executable),
                "Root node with redirect or executable flag"
            );
        }

        let mut pending: Vec<usize> = self
            .nodes
            .iter()
            .map(|x| usize::from(x.redirect.is_some()))
            .collect();
        let mut sources = vec![Vec::new(); n];
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(r) = node.redirect {
                sources[r].push(i);
            }
        }
        ensure!(
            kahn(&mut pending, &sources) == n,
            "Impossible command tree: redirect cycle"
        );

        let mut pending: Vec<usize> = self.nodes.iter().map(|x| x.children.len()).collect();
        let mut parents = vec![Vec::new(); n];
        for (i, node) in self.nodes.iter().enumerate() {
            for &c in &node.children {
                parents[c].push(i);
            }
        }
        ensure!(
            kahn(&mut pending, &parents) == n,
            "Impossible command tree: child cycle"
        );
        Ok(())
    }
}

fn kahn(pending: &mut [usize], dependents: &[Vec<usize>]) -> usize {
    let mut queue: Vec<usize> = (0..pending.len()).filter(|&i| pending[i] == 0).collect();
    let mut resolved = 0;
    while let Some(x) = queue.pop() {
        resolved += 1;
        for &d in &dependents[x] {
            pending[d] -= 1;
            if pending[d] == 0 {
                queue.push(d);
            }
        }
    }
    resolved
}

fn put_bounds<T, const N: usize>(
    b: &mut BytesMut,
    min: Option<T>,
    max: Option<T>,
    f: fn(T) -> [u8; N],
) {
    b.put_u8(u8::from(min.is_some()) | (u8::from(max.is_some()) << 1));
    for v in [min, max].into_iter().flatten() {
        b.extend_from_slice(&f(v));
    }
}

impl Tree {
    pub fn serialize(&self) -> BytesMut {
        let mut b = packet(PACKET_ID);
        write_varint(&mut b, self.nodes.len() as i32);
        for node in &self.nodes {
            let mut flags = match node.kind {
                Kind::Root => TYPE_ROOT,
                Kind::Literal(_) => TYPE_LITERAL,
                Kind::Argument { .. } => TYPE_ARGUMENT,
            };
            if node.executable {
                flags |= FLAG_EXECUTABLE;
            }
            if node.redirect.is_some() {
                flags |= FLAG_REDIRECT;
            }
            if let Kind::Argument {
                suggestions: Some(_),
                ..
            } = node.kind
            {
                flags |= FLAG_SUGGESTIONS;
            }
            if node.restricted {
                flags |= FLAG_RESTRICTED;
            }
            b.put_u8(flags);
            write_varint(&mut b, node.children.len() as i32);
            for &c in &node.children {
                write_varint(&mut b, c as i32);
            }
            if let Some(r) = node.redirect {
                write_varint(&mut b, r as i32);
            }
            match &node.kind {
                Kind::Root => {}
                Kind::Literal(name) => write_string(&mut b, name),
                Kind::Argument {
                    name,
                    parser,
                    suggestions,
                } => {
                    write_string(&mut b, name);
                    write_varint(&mut b, parser.id);
                    match &parser.props {
                        Props::None => {}
                        Props::Float { min, max } => {
                            put_bounds(&mut b, *min, *max, u32::to_be_bytes)
                        }
                        Props::Double { min, max } => {
                            put_bounds(&mut b, *min, *max, u64::to_be_bytes)
                        }
                        Props::Int { min, max } => put_bounds(&mut b, *min, *max, i32::to_be_bytes),
                        Props::Long { min, max } => {
                            put_bounds(&mut b, *min, *max, i64::to_be_bytes)
                        }
                        Props::String(kind) => write_varint(&mut b, *kind as i32),
                        Props::Flags(f) => b.put_u8(*f),
                        Props::Time { min } => b.put_i32(*min),
                        Props::Registry(r) => write_string(&mut b, r),
                    }
                    if let Some(s) = suggestions {
                        write_string(&mut b, s);
                    }
                }
            }
        }
        write_varint(&mut b, self.root as i32);
        b
    }

    fn compact(&self, keep: &[bool]) -> Tree {
        let n = self.nodes.len();
        let mut index = vec![usize::MAX; n];
        let mut order = Vec::new();
        let mut queue = VecDeque::from([self.root]);
        while let Some(x) = queue.pop_front() {
            if index[x] != usize::MAX || !keep[x] {
                continue;
            }
            index[x] = order.len();
            order.push(x);
            queue.extend(self.nodes[x].children.iter().copied());
            queue.extend(self.nodes[x].redirect);
        }
        let nodes = order
            .iter()
            .map(|&x| {
                let old = &self.nodes[x];
                Node {
                    children: old
                        .children
                        .iter()
                        .filter(|&&c| keep[c])
                        .map(|&c| index[c])
                        .collect(),

                    redirect: old.redirect.filter(|&r| keep[r]).map(|r| index[r]),
                    ..old.clone()
                }
            })
            .collect();
        Tree { nodes, root: 0 }
    }

    fn paths(&self) -> Vec<Option<usize>> {
        let mut parent = vec![None; self.nodes.len()];
        let mut seen = vec![false; self.nodes.len()];
        seen[self.root] = true;
        let mut queue = VecDeque::from([self.root]);
        while let Some(x) = queue.pop_front() {
            for &c in &self.nodes[x].children {
                if !seen[c] {
                    seen[c] = true;
                    parent[c] = Some(x);
                    queue.push_back(c);
                }
            }
        }
        parent
    }

    fn path(&self, parents: &[Option<usize>], mut i: usize) -> String {
        let mut parts = Vec::new();
        for _ in 0..64 {
            match &self.nodes[i].kind {
                Kind::Root => break,
                Kind::Literal(n) => parts.push(n.clone()),
                Kind::Argument { name, .. } => parts.push(format!("<{name}>")),
            }
            match parents[i] {
                Some(p) => i = p,
                None => break,
            }
        }
        parts.reverse();
        format!("/{}", parts.join(" "))
    }
}

impl Tree {
    pub fn sanitize(&self, registries: &ClientRegistries, report: &mut Report) -> Tree {
        let n = self.nodes.len();
        let parents_for_log = self.paths();
        let mut nodes = self.nodes.clone();
        let mut removed = vec![false; n];
        let mut queue = Vec::new();
        for (i, node) in nodes.iter_mut().enumerate() {
            let Kind::Argument {
                parser,
                suggestions,
                ..
            } = &mut node.kind
            else {
                continue;
            };
            let Props::Registry(registry) = &parser.props else {
                continue;
            };
            if !REGISTRY_LOOKUP.contains(&parser.name()) || registries.contains(registry) {
                continue;
            }
            let registry = registry.clone();
            if node.children.is_empty() && node.redirect.is_none() {
                *parser = Parser::string(StringKind::Greedy);
                suggestions.get_or_insert_with(|| ASK_SERVER.into());
                report
                    .converted
                    .push((self.path(&parents_for_log, i), registry));
            } else {
                removed[i] = true;
                queue.push(i);
                report
                    .pruned
                    .push((self.path(&parents_for_log, i), registry));
            }
        }

        let mut live: Vec<usize> = nodes.iter().map(|x| x.children.len()).collect();
        let mut parents = vec![Vec::new(); n];
        let mut sources = vec![Vec::new(); n];
        for (i, node) in nodes.iter().enumerate() {
            for &c in &node.children {
                parents[c].push(i);
            }
            if let Some(r) = node.redirect {
                sources[r].push(i);
            }
        }
        while let Some(x) = queue.pop() {
            for &p in &parents[x] {
                live[p] -= 1;
                let dead = live[p] == 0 && !nodes[p].executable && nodes[p].redirect.is_none();
                if dead && !removed[p] && p != self.root {
                    removed[p] = true;
                    report.cascaded += 1;
                    queue.push(p);
                }
            }
            for &s in &sources[x] {
                if !removed[s] && s != self.root {
                    removed[s] = true;
                    report.cascaded += 1;
                    queue.push(s);
                }
            }
        }
        let keep: Vec<bool> = removed.iter().map(|r| !r).collect();
        Tree {
            nodes,
            root: self.root,
        }
        .compact(&keep)
    }

    pub fn merge_proxy_commands(&self, report: &mut Report) -> Tree {
        let mut tree = self.clone();
        let root = tree.root;
        let mut kept = Vec::with_capacity(tree.nodes[root].children.len() + PROXY_COMMANDS.len());
        let mut seen = HashSet::new();
        for &c in &tree.nodes[root].children {
            match tree.nodes[c].name() {
                Some(name) if PROXY_COMMANDS.contains(&name) => {
                    if seen.insert(name.to_string()) {
                        report.conflicts.push(name.to_string());
                    }
                }
                _ => kept.push(c),
            }
        }
        let base = tree.nodes.len();
        let add = |tree: &mut Tree, node: Node| {
            tree.nodes.push(node);
            tree.nodes.len() - 1
        };
        for name in ["omar", "online", "ping"] {
            kept.push(add(&mut tree, Node::literal(name, true, Vec::new())));
        }
        let address = add(
            &mut tree,
            Node::argument("address", Parser::string(StringKind::Greedy)),
        );
        kept.push(add(
            &mut tree,
            Node::literal("connect", false, vec![address]),
        ));
        let target = add(
            &mut tree,
            Node::argument("target", Parser::string(StringKind::Word)),
        );
        kept.push(add(&mut tree, Node::literal("version", true, vec![target])));
        let args = add(
            &mut tree,
            Node::argument("args", Parser::string(StringKind::Greedy)),
        );
        kept.push(add(&mut tree, Node::literal("bots", true, vec![args])));
        let settings_args = add(
            &mut tree,
            Node::argument("args", Parser::string(StringKind::Greedy)),
        );
        kept.push(add(
            &mut tree,
            Node::literal("settings", true, vec![settings_args]),
        ));
        let plan_args = add(
            &mut tree,
            Node::argument("args", Parser::string(StringKind::Greedy)),
        );
        kept.push(add(&mut tree, Node::literal("plan", true, vec![plan_args])));
        kept.push(add(&mut tree, Node::literal("plans", true, Vec::new())));
        let page = add(
            &mut tree,
            Node::argument("page", Parser::string(StringKind::Word)),
        );
        kept.push(add(&mut tree, Node::literal("help", true, vec![page])));
        debug_assert_eq!(tree.nodes.len(), base + 16);
        tree.nodes[root].children = kept;
        let keep = vec![true; tree.nodes.len()];
        tree.compact(&keep)
    }
}

pub fn client_tree(p: &[u8], registries: &ClientRegistries) -> Result<(BytesMut, Report)> {
    let tree = parse(p)?;
    let mut report = Report {
        nodes_in: tree.nodes.len(),
        ..Report::default()
    };
    let tree = tree
        .sanitize(registries, &mut report)
        .merge_proxy_commands(&mut report);
    let out = tree.serialize();

    let again = parse(&out).context("Sanitized tree failed re-parse")?;
    ensure!(again == tree, "Sanitized tree changed on re-parse");
    report.nodes_out = tree.nodes.len();
    Ok((out, report))
}

pub fn log_report(report: &Report, backend_protocol: i32) {
    if !report.changed() {
        tracing::debug!(
            backend_protocol,
            nodes = report.nodes_out,
            "Command tree merged without changes"
        );
        return;
    }
    tracing::info!(
        backend_protocol,
        nodes_in = report.nodes_in,
        nodes_out = report.nodes_out,
        converted = report.converted.len(),
        pruned = report.pruned.len(),
        cascaded = report.cascaded,
        conflicts = ?report.conflicts,
        "Command tree sanitized for the client"
    );
    for (path, registry) in report.converted.iter().take(MAX_LOGGED) {
        tracing::info!("Command argument {path} ({registry} missing on client) -> greedy string");
    }
    for (path, registry) in report.pruned.iter().take(MAX_LOGGED) {
        tracing::info!("Command branch {path} removed ({registry} missing on client)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESOURCE: i32 = 46;
    const RESOURCE_KEY: i32 = 47;
    const INTEGER: i32 = 3;
    const ENTITY: i32 = 6;

    fn lit(name: &str, executable: bool, children: Vec<usize>) -> Node {
        Node::literal(name, executable, children)
    }
    fn arg(name: &str, id: i32, props: Props, executable: bool, children: Vec<usize>) -> Node {
        Node {
            kind: Kind::Argument {
                name: name.into(),
                parser: Parser { id, props },
                suggestions: None,
            },
            executable,
            restricted: false,
            children,
            redirect: None,
        }
    }
    fn root(children: Vec<usize>) -> Node {
        Node {
            kind: Kind::Root,
            executable: false,
            restricted: false,
            children,
            redirect: None,
        }
    }
    fn reg(name: &str) -> Props {
        Props::Registry(name.into())
    }
    fn tree(nodes: Vec<Node>) -> Tree {
        Tree { nodes, root: 0 }
    }
    fn synced() -> ClientRegistries {
        let mut r = ClientRegistries::new();
        for name in ["timeline", "worldgen/biome", "enchantment", "damage_type"] {
            r.insert(name).unwrap();
        }
        r
    }

    fn child<'a>(t: &'a Tree, parent: usize, name: &str) -> Option<(usize, &'a Node)> {
        t.nodes[parent]
            .children
            .iter()
            .map(|&c| (c, &t.nodes[c]))
            .find(|(_, n)| n.name() == Some(name))
    }
    fn walk(t: &Tree, path: &[&str]) -> Option<usize> {
        let mut at = t.root;
        for p in path {
            at = child(t, at, p)?.0;
        }
        Some(at)
    }
    fn run(t: &Tree, r: &ClientRegistries) -> (Tree, Report) {
        let (out, report) = client_tree(&t.serialize(), r).unwrap();
        (parse(&out).unwrap(), report)
    }
    fn root_names(t: &Tree) -> Vec<&str> {
        t.nodes[t.root]
            .children
            .iter()
            .filter_map(|&c| t.nodes[c].name())
            .collect()
    }

    fn translated_26_3() -> BytesMut {
        let fixture = include_bytes!("../../tests/fixtures/commands_26_3_p777.bin");
        let mut t = crate::translation::pumbo::Translation::new().unwrap();

        t.translate(&packet(3), true).unwrap();
        let out = t.translate(fixture, true).unwrap();
        out.client
            .into_iter()
            .find(|p| id(p).unwrap() == PACKET_ID)
            .expect("translated commands packet")
    }

    fn recorded_774() -> ClientRegistries {
        let mut r = ClientRegistries::new();
        let synced = pumbo_data::synced(pumbo_protocol::ProtocolVersion(774))
            .unwrap()
            .unwrap();
        for s in &synced.registries {
            r.insert(&s.name).unwrap();
        }
        r
    }

    #[test]
    fn world_clock_regression_26_3() {
        let p = translated_26_3();

        let before = parse(&p).unwrap();
        let has_clock = |t: &Tree| {
            t.nodes.iter().any(|n| {
                matches!(&n.kind, Kind::Argument { parser, .. }
                    if parser.props == reg("minecraft:world_clock"))
            })
        };
        assert!(has_clock(&before));
        let registries = recorded_774();
        assert!(registries.contains("minecraft:timeline"));
        assert!(!registries.contains("minecraft:world_clock"));
        let (out, report) = client_tree(&p, &registries).unwrap();
        let after = parse(&out).unwrap();
        assert!(!has_clock(&after));

        for n in &after.nodes {
            if let Kind::Argument { parser, .. } = &n.kind {
                if let (true, Props::Registry(r)) =
                    (REGISTRY_LOOKUP.contains(&parser.name()), &parser.props)
                {
                    assert!(registries.contains(r), "{r}");
                }
            }
        }
        assert!(walk(&after, &["time", "of"]).is_none(), "{report:?}");
        assert!(report
            .pruned
            .iter()
            .any(|(p, r)| p == "/time of <clock>" && r == "minecraft:world_clock"));

        let q = walk(&after, &["time", "query", "timeline"]).unwrap();
        assert!(matches!(&after.nodes[q].kind, Kind::Argument { parser, .. }
            if parser.props == reg("minecraft:timeline")));
        assert!(walk(&after, &["time", "set", "time"]).is_some());
        assert!(walk(&after, &["time", "query", "timeline", "repetition"]).is_some());
        assert!(walk(&after, &["execute", "run"]).is_some());
        for name in PROXY_COMMANDS {
            assert_eq!(root_names(&after).iter().filter(|n| **n == name).count(), 1);
        }
        assert!(after.nodes.len() > 2000, "{}", after.nodes.len());
    }

    #[test]
    fn native_1_21_11_tree_is_unchanged_except_proxy_commands() {
        let p = include_bytes!("../../tests/fixtures/commands_1_21_11_p774.bin");
        let before = parse(p).unwrap();
        let (out, report) = client_tree(p, &recorded_774()).unwrap();
        let after = parse(&out).unwrap();
        assert!(report.converted.is_empty() && report.pruned.is_empty());

        assert_eq!(report.conflicts, ["help", "version"]);
        assert_eq!(
            root_names(&after).len(),
            root_names(&before).len() - report.conflicts.len() + PROXY_COMMANDS.len()
        );

        let vanilla_version = walk(&before, &["version"]).unwrap();
        assert!(before.nodes[vanilla_version].children.is_empty());
        let replaced_nodes = report
            .conflicts
            .iter()
            .map(|name| 1 + before.nodes[walk(&before, &[name]).unwrap()].children.len())
            .sum::<usize>();
        assert_eq!(after.nodes.len(), before.nodes.len() - replaced_nodes + 16);
        for name in root_names(&before) {
            assert!(walk(&after, &[name]).is_some(), "{name}");
        }
    }

    #[test]
    fn compatible_command_keeps_children_flags_and_properties() {
        let mut target = arg("targets", ENTITY, Props::Flags(2), false, vec![2]);
        if let Kind::Argument { suggestions, .. } = &mut target.kind {
            *suggestions = Some("minecraft:summonable_entities".into());
        }
        target.restricted = true;
        let t = tree(vec![
            root(vec![1]),
            lit("give", false, vec![3]),
            arg(
                "count",
                INTEGER,
                Props::Int {
                    min: Some(1),
                    max: Some(64),
                },
                true,
                vec![],
            ),
            target,
        ]);
        let (out, report) = run(&t, &synced());
        assert!(!report.changed() || report.conflicts.is_empty());
        let give = walk(&out, &["give"]).unwrap();
        assert!(!out.nodes[give].executable);
        let targets = walk(&out, &["give", "targets"]).unwrap();
        let n = &out.nodes[targets];
        assert!(n.restricted && !n.executable);
        assert_eq!(
            n.kind,
            Kind::Argument {
                name: "targets".into(),
                parser: Parser {
                    id: ENTITY,
                    props: Props::Flags(2)
                },
                suggestions: Some("minecraft:summonable_entities".into()),
            }
        );
        let count = walk(&out, &["give", "targets", "count"]).unwrap();
        assert!(out.nodes[count].executable);
        assert!(
            matches!(&out.nodes[count].kind, Kind::Argument { parser, .. }
            if parser.props == Props::Int { min: Some(1), max: Some(64) })
        );
    }

    #[test]
    fn redirects_survive_and_are_reindexed() {
        let mut run_ = lit("run", false, vec![]);
        run_.redirect = Some(0);
        let mut targets = arg("targets", ENTITY, Props::Flags(0), false, vec![]);
        targets.redirect = Some(1);
        let mut tp = lit("tp", false, vec![]);
        tp.redirect = Some(6);
        let t = tree(vec![
            root(vec![5, 1, 4, 6]),
            lit("execute", false, vec![2, 3]),
            run_,
            lit("as", false, vec![7]),
            tp,
            lit("zzz", true, vec![]),
            lit("teleport", false, vec![8]),
            targets,
            arg("dest", ENTITY, Props::Flags(1), true, vec![]),
        ]);
        let (out, _) = run(&t, &synced());
        let execute = walk(&out, &["execute"]).unwrap();
        assert_eq!(
            out.nodes[walk(&out, &["execute", "run"]).unwrap()].redirect,
            Some(out.root)
        );
        assert_eq!(
            out.nodes[walk(&out, &["execute", "as", "targets"]).unwrap()].redirect,
            Some(execute)
        );
        assert_eq!(
            out.nodes[walk(&out, &["tp"]).unwrap()].redirect,
            walk(&out, &["teleport"])
        );
        assert!(out.nodes[walk(&out, &["zzz"]).unwrap()].executable);
    }

    #[test]
    fn incompatible_leaf_becomes_greedy_string_with_suggestions() {
        let t = tree(vec![
            root(vec![1]),
            lit("clock", false, vec![2]),
            arg("id", RESOURCE, reg("minecraft:world_clock"), true, vec![]),
        ]);
        let (out, report) = run(&t, &synced());
        let id_ = walk(&out, &["clock", "id"]).unwrap();
        assert!(out.nodes[id_].executable);
        assert_eq!(
            out.nodes[id_].kind,
            Kind::Argument {
                name: "id".into(),
                parser: Parser::string(StringKind::Greedy),
                suggestions: Some(ASK_SERVER.into()),
            }
        );
        assert_eq!(
            report.converted,
            [("/clock <id>".into(), "minecraft:world_clock".into())]
        );
    }

    #[test]
    fn multiple_incompatible_branches_cascade() {
        let mut e = lit("e", false, vec![]);
        e.redirect = Some(7);
        let t = tree(vec![
            root(vec![1, 6, 9, 10]),
            lit("a", false, vec![2, 4]),
            arg("x", RESOURCE, reg("minecraft:world_clock"), false, vec![3]),
            lit("b", true, vec![]),
            lit("lit2", true, vec![]),
            lit("unused", true, vec![]),
            lit("c", false, vec![7]),
            arg(
                "y",
                RESOURCE,
                reg("minecraft:other_missing"),
                false,
                vec![8],
            ),
            lit("d", true, vec![]),
            e,
            lit("f", false, vec![11]),
            arg(
                "k",
                RESOURCE_KEY,
                reg("minecraft:world_clock"),
                true,
                vec![],
            ),
        ]);
        let (out, report) = run(&t, &synced());
        assert_eq!(report.pruned.len(), 2);
        assert!(walk(&out, &["a", "x"]).is_none());
        assert!(walk(&out, &["a", "lit2"]).is_some());
        assert!(walk(&out, &["c"]).is_none());
        assert!(walk(&out, &["e"]).is_none());
        assert!(walk(&out, &["f", "k"]).is_some());
        assert_eq!(report.cascaded, 2, "{report:?}");

        assert!(!out.nodes.iter().any(|n| n.name() == Some("unused")));
        assert!(!out
            .nodes
            .iter()
            .any(|n| matches!(n.name(), Some("b" | "d" | "x" | "y"))));
    }

    #[test]
    fn executable_node_survives_losing_children() {
        let t = tree(vec![
            root(vec![1]),
            lit("cmd", true, vec![2]),
            arg("x", RESOURCE, reg("minecraft:world_clock"), false, vec![3]),
            lit("go", true, vec![]),
        ]);
        let (out, _) = run(&t, &synced());
        let cmd = walk(&out, &["cmd"]).unwrap();
        assert!(out.nodes[cmd].executable && out.nodes[cmd].children.is_empty());
    }

    #[test]
    fn name_conflicts_proxy_wins() {
        let t = tree(vec![
            root(vec![1, 2, 3]),
            lit("version", true, vec![]),
            lit("ping", false, vec![4]),
            lit("plugins", true, vec![]),
            arg(
                "host",
                INTEGER,
                Props::Int {
                    min: None,
                    max: None,
                },
                true,
                vec![],
            ),
        ]);
        let (out, report) = run(&t, &synced());
        assert_eq!(report.conflicts, ["version", "ping"]);
        let names = root_names(&out);
        assert_eq!(
            names,
            [
                "plugins", "omar", "online", "ping", "connect", "version", "bots", "settings",
                "plan", "plans", "help"
            ]
        );
        assert!(child(&out, walk(&out, &["ping"]).unwrap(), "host").is_none());
        let addr = walk(&out, &["connect", "address"]).unwrap();
        assert!(
            matches!(&out.nodes[addr].kind, Kind::Argument { parser, .. }
            if parser.props == Props::String(StringKind::Greedy))
        );
        assert!(walk(&out, &["version", "target"]).is_some());

        let (again, report2) = run(&out, &synced());
        assert_eq!(root_names(&again), names);
        assert_eq!(report2.conflicts.len(), PROXY_COMMANDS.len());
    }

    #[test]
    fn serialization_round_trips() {
        let p = include_bytes!("../../tests/fixtures/commands_1_21_11_p774.bin");
        let t = parse(p).unwrap();
        let again = parse(&t.serialize()).unwrap();
        assert_eq!(t, again);

        assert_eq!(&t.serialize()[..], &p[..]);
    }

    fn raw(body: &[u8]) -> Vec<u8> {
        let mut p = vec![PACKET_ID as u8];
        p.extend_from_slice(body);
        p
    }

    #[test]
    fn rejects_invalid_indices_and_structure() {
        assert!(parse(&raw(&[1, 0, 1, 5, 0])).is_err());

        assert!(parse(&raw(&[1, 0, 0, 3])).is_err());

        assert!(parse(&raw(&[2, 0, 1, 1, 1, 1, b'a', 1])).is_err());

        assert!(parse(&raw(&[2, 0, 0, 0, 0, 0])).is_err());

        assert!(parse(&raw(&[3, 0, 1, 1, 9, 0, 2, 1, b'a', 9, 0, 1, 1, b'b', 0])).is_err());

        assert!(parse(&raw(&[3, 0, 1, 1, 1, 1, 2, 1, b'a', 1, 1, 1, 1, b'b', 0])).is_err());

        assert!(parse(&raw(&[2, 0, 1, 1, 9, 0, 1, 1, b'a', 0])).is_err());

        assert!(parse(&raw(&[1, 0x40, 0, 0])).is_err());
        assert!(parse(&raw(&[2, 0, 1, 1, 3, 0, 1, b'a', 0])).is_err());

        assert!(parse(&raw(&[2, 0, 1, 1, 2, 0, 1, b'a', 57, 0])).is_err());

        assert!(parse(&raw(&[2, 0, 1, 1, 6, 0, 1, b'a', 5, 3, 0])).is_err());
        assert!(parse(&raw(&[2, 0, 1, 1, 6, 0, 1, b'a', 3, 4, 0])).is_err());
        assert!(parse(&raw(&[2, 0, 1, 1, 6, 0, 1, b'a', 46, 1, b'A', 0])).is_err());

        assert!(parse(&raw(&[2, 0, 1, 1, 0x15, 0, 1, b'a', 0])).is_err());

        assert!(parse(&raw(&[1, 0, 0, 0, 0])).is_err());
        assert!(parse(&[0x11, 1, 0, 0, 0]).is_err());

        assert!(parse(&raw(&[1, 0, 0, 0])).is_ok());
    }

    #[test]
    fn rejects_truncated_data_everywhere() {
        let p = include_bytes!("../../tests/fixtures/commands_1_21_11_p774.bin");
        for len in (0..p.len()).step_by(97).chain(p.len() - 8..p.len()) {
            assert!(parse(&p[..len]).is_err(), "len {len}");
        }
        let small = Tree {
            nodes: vec![
                root(vec![1]),
                arg(
                    "n",
                    2,
                    Props::Double {
                        min: Some(0),
                        max: Some(1),
                    },
                    true,
                    vec![],
                ),
            ],
            root: 0,
        }
        .serialize();
        for len in 0..small.len() {
            assert!(parse(&small[..len]).is_err(), "len {len}");
        }
        assert!(parse(&small).is_ok());
    }

    #[test]
    fn enforces_size_limits() {
        let mut p = BytesMut::new();
        write_varint(&mut p, PACKET_ID);

        write_varint(&mut p, 50_000);
        p.extend_from_slice(&[0; 16]);
        assert!(parse(&p).is_err());

        let mut p = packet(PACKET_ID);
        write_varint(&mut p, MAX_NODES as i32 + 1);
        p.extend_from_slice(&vec![0; 2 * MAX_NODES + 4]);
        assert!(parse(&p).is_err());

        let mut p = packet(PACKET_ID);
        write_varint(&mut p, -1);
        assert!(parse(&p).is_err());

        assert!(parse(&raw(&[1, 0, 0x7f, 0])).is_err());

        let mut p = packet(PACKET_ID);
        write_varint(&mut p, 2);
        p.extend_from_slice(&[0, 1, 1, 1, 0]);
        write_string(&mut p, &"a".repeat(MAX_STRING_CHARS + 1));
        write_varint(&mut p, 0);
        assert!(parse(&p).is_err());

        let mut r = ClientRegistries::new();
        for i in 0..MAX_REGISTRIES {
            r.insert(&format!("x:r{i}")).unwrap();
        }
        assert!(r.insert("x:overflow").is_err());
        assert!(r.insert("x:r0").is_ok());
    }

    #[test]
    fn registry_tracking() {
        let mut r = ClientRegistries::new();
        let mut p = packet(REGISTRY_DATA_ID);
        write_string(&mut p, "minecraft:timeline");
        write_varint(&mut p, 0);
        r.observe(&p).unwrap();
        assert!(r.contains("timeline") && r.contains("minecraft:timeline"));
        assert!(r.contains("minecraft:item"), "static registry");
        assert!(!r.contains("minecraft:world_clock"));
        assert!(r.observe(&packet(0x08)).is_err());
        r.clear();
        assert!(!r.contains("minecraft:timeline"));
    }

    #[test]
    fn recording_sends_timeline() {
        let v = pumbo_protocol::ProtocolVersion(774);
        let Some(rec) = pumbo_data::full_registry_data(v) else {
            eprintln!(
                "no 774 recording embedded; synced.txt covered by world_clock_regression_26_3"
            );
            return;
        };
        let mut r = pumbo_protocol::types::Reader::new(rec.strip_prefix(b"PUMBOREC1\n").unwrap());
        let mut regs = ClientRegistries::new();
        while !r.is_empty() {
            let (phase, direction, pid) = (r.u8().unwrap(), r.u8().unwrap(), r.varint().unwrap());
            let len = usize::try_from(r.varint().unwrap()).unwrap();
            let payload = r.take(len).unwrap();
            if phase == 3 && direction == 0 && pid == REGISTRY_DATA_ID {
                let mut p = packet(pid);
                p.extend_from_slice(payload);
                regs.observe(&p).unwrap();
            }
        }
        assert!(regs.contains("minecraft:timeline"));
        assert!(!regs.contains("minecraft:world_clock"));
    }
}
