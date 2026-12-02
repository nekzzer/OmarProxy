use super::{
    entities::{Collider, Entities, Movement},
    inventory::CHEST_CONTAINER_SLOT,
    physics::{self, Body},
    world::{parse_sections, Collision, World},
    BotStatus,
};
use crate::protocol::*;
use anyhow::{bail, ensure, Context, Result};
use bytes::{Buf, BufMut, BytesMut};
use pumbo_protocol::{Direction, Phase, ProtocolVersion};
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    sync::{Arc, Mutex, OnceLock},
};
use tokio::{
    io::{AsyncWriteExt, BufReader, BufWriter},
    time::{interval, timeout, Duration, MissedTickBehavior},
};

trait ResolveName {
    fn resolve(self, protocol: i32) -> &'static str;
}
impl ResolveName for &'static str {
    fn resolve(self, _protocol: i32) -> &'static str {
        self
    }
}
impl<F: FnOnce(i32) -> &'static str> ResolveName for F {
    fn resolve(self, protocol: i32) -> &'static str {
        self(protocol)
    }
}

macro_rules! ids {
    ($($field:ident: $phase:ident $dir:ident $name:expr,)*) => {
        pub struct Ids { $($field: i32,)* }
        impl Ids {
            fn build(protocol: i32) -> Result<Self> {
                let t = pumbo_data::tables(ProtocolVersion(protocol))?;
                Ok(Self { $($field: {
                    let name = $name.resolve(protocol);
                    t.packet_id(Phase::$phase, Direction::$dir, name)
                        .with_context(|| format!("no packet {name} in {protocol}"))?
                },)* })
            }
        }
    };
}

ids! {
    login_disconnect: Login Clientbound "login_disconnect",
    login_hello: Login Clientbound "hello",
    login_finished: Login Clientbound "login_finished",
    login_compression: Login Clientbound "login_compression",
    login_query: Login Clientbound "custom_query",
    login_cookie: Login Clientbound "cookie_request",
    s_login_query: Login Serverbound "custom_query_answer",
    s_login_ack: Login Serverbound "login_acknowledged",
    s_login_cookie: Login Serverbound "cookie_response",
    c_cookie: Configuration Clientbound "cookie_request",
    c_disconnect: Configuration Clientbound "disconnect",
    c_finish: Configuration Clientbound "finish_configuration",
    c_keep_alive: Configuration Clientbound "keep_alive",
    c_ping: Configuration Clientbound "ping",
    c_pack_push: Configuration Clientbound "resource_pack_push",
    c_known_packs: Configuration Clientbound "select_known_packs",
    c_code_of_conduct: Configuration Clientbound "code_of_conduct",
    c_show_dialog: Configuration Clientbound "show_dialog",
    sc_custom_click: Configuration Serverbound "custom_click_action",
    sc_information: Configuration Serverbound "client_information",
    sc_cookie: Configuration Serverbound "cookie_response",
    sc_custom_payload: Configuration Serverbound "custom_payload",
    sc_finish: Configuration Serverbound "finish_configuration",
    sc_keep_alive: Configuration Serverbound "keep_alive",
    sc_pong: Configuration Serverbound "pong",
    sc_pack: Configuration Serverbound "resource_pack",
    sc_known_packs: Configuration Serverbound "select_known_packs",
    sc_accept_conduct: Configuration Serverbound "accept_code_of_conduct",
    p_cookie: Play Clientbound "cookie_request",
    p_block_update: Play Clientbound "block_update",
    p_block_changed_ack: Play Clientbound "block_changed_ack",
    p_container_content: Play Clientbound "container_set_content",
    p_container_slot: Play Clientbound "container_set_slot",
    p_container_close: Play Clientbound "container_close",
    p_open_screen: Play Clientbound "open_screen",
    p_player_inventory: Play Clientbound "set_player_inventory",
    p_held_slot: Play Clientbound "set_held_slot",
    p_batch_finished: Play Clientbound "chunk_batch_finished",
    p_disconnect: Play Clientbound "disconnect",
    p_explode: Play Clientbound "explode",
    p_forget_chunk: Play Clientbound "forget_level_chunk",
    p_game_event: Play Clientbound "game_event",
    p_keep_alive: Play Clientbound "keep_alive",
    p_chunk: Play Clientbound "level_chunk_with_light",
    p_login: Play Clientbound "login",
    p_map_data: Play Clientbound "map_item_data",
    p_ping: Play Clientbound "ping",
    p_abilities: Play Clientbound "player_abilities",
    p_position: Play Clientbound "player_position",
    p_pack_push: Play Clientbound "resource_pack_push",
    p_respawn: Play Clientbound "respawn",
    p_section_update: Play Clientbound "section_blocks_update",
    p_motion: Play Clientbound "set_entity_motion",
    p_health: Play Clientbound "set_health",
    p_attributes: Play Clientbound "update_attributes",
    p_add_entity: Play Clientbound "add_entity",
    p_move_entity: Play Clientbound "move_entity_pos",
    p_move_entity_rot: Play Clientbound "move_entity_pos_rot",
    p_sync_entity: Play Clientbound "entity_position_sync",
    p_teleport_entity: Play Clientbound "teleport_entity",
    p_remove_entities: Play Clientbound "remove_entities",
    p_entity_data: Play Clientbound "set_entity_data",
    p_passengers: Play Clientbound "set_passengers",
    p_start_config: Play Clientbound "start_configuration",
    p_add_effect: Play Clientbound "update_mob_effect",
    p_block_event: Play Clientbound "block_event",
    p_border_init: Play Clientbound "initialize_border",
    p_border_center: Play Clientbound "set_border_center",
    p_border_lerp: Play Clientbound "set_border_lerp_size",
    p_border_size: Play Clientbound "set_border_size",
    p_remove_effect: Play Clientbound "remove_mob_effect",
    sp_accept_teleport: Play Serverbound "accept_teleportation",
    sp_batch_received: Play Serverbound "chunk_batch_received",
    sp_client_command: Play Serverbound "client_command",
    sp_tick_end: Play Serverbound "client_tick_end",
    sp_config_ack: Play Serverbound "configuration_acknowledged",
    sp_cookie: Play Serverbound "cookie_response",
    sp_keep_alive: Play Serverbound "keep_alive",
    sp_move_pos: Play Serverbound "move_player_pos",
    sp_move_pos_rot: Play Serverbound "move_player_pos_rot",
    sp_move_rot: Play Serverbound "move_player_rot",
    sp_move_status: Play Serverbound "move_player_status_only",
    sp_player_input: Play Serverbound "player_input",
    sp_player_command: Play Serverbound "player_command",
    sp_player_action: Play Serverbound "player_action",
    sp_container_click: Play Serverbound "container_click",
    sp_container_close: Play Serverbound "container_close",
    sp_interact: Play Serverbound "interact",
    sp_attack: Play Serverbound |p| if p >= 777 { "attack" } else { "interact" },
    sp_set_carried: Play Serverbound "set_carried_item",
    sp_use_item: Play Serverbound "use_item",
    sp_swing: Play Serverbound |p| if p >= 777 { "punch" } else { "swing" },
    sp_loaded: Play Serverbound "player_loaded",
    sp_pong: Play Serverbound "pong",
    sp_pack: Play Serverbound "resource_pack",
    sp_chat_command: Play Serverbound "chat_command",
    sp_chat: Play Serverbound "chat",
    p_system_chat: Play Clientbound "system_chat",
    p_player_chat: Play Clientbound "player_chat",
    p_disguised_chat: Play Clientbound "disguised_chat",
    p_show_dialog: Play Clientbound "show_dialog",
    sp_custom_click: Play Serverbound "custom_click_action",
}

impl Ids {
    pub fn get(protocol: i32) -> Result<&'static Ids> {
        static I774: OnceLock<Ids> = OnceLock::new();
        static I777: OnceLock<Ids> = OnceLock::new();
        let cell = match protocol {
            774 => &I774,
            777 => &I777,
            _ => bail!("боты поддерживают только 1.21.11 (774) и 26.3 (777), не {protocol}"),
        };
        if let Some(i) = cell.get() {
            return Ok(i);
        }
        let built = Self::build(protocol)?;
        Ok(cell.get_or_init(|| built))
    }
}

pub fn offline_uuid(name: &str) -> [u8; 16] {
    let mut hash = md5::compute(format!("OfflinePlayer:{name}")).0;
    hash[6] = (hash[6] & 15) | 0x30;
    hash[8] = (hash[8] & 63) | 0x80;
    hash
}

pub(crate) fn incoming_chat(payload: &[u8], signed: bool) -> Option<String> {
    use ghast::protocol::{
        chat::nbt_to_plain_text,
        v26_2::play::clientbound::{PlayerChat, ProfilelessChat},
        Decode, Reader,
    };
    let bytes = bytes::Bytes::copy_from_slice(payload);
    let mut r = Reader::new(&bytes);
    let (name, message) = if signed {
        let p = PlayerChat::decode(&mut r).ok()?;
        if p.filter_type != 0 {
            return None;
        }
        (
            p.network_name,
            p.unsigned_chat_content
                .as_ref()
                .map(nbt_to_plain_text)
                .unwrap_or_else(|| p.plain_message.to_string()),
        )
    } else {
        let p = ProfilelessChat::decode(&mut r).ok()?;
        (p.name, nbt_to_plain_text(&p.message))
    };
    let sender = nbt_to_plain_text(&name);
    Some(if sender.is_empty() {
        message
    } else {
        format!("<{sender}> {message}")
    })
}

fn get_f64s<const N: usize>(c: &mut Cursor<&[u8]>) -> Result<[f64; N]> {
    ensure!(c.remaining() >= N * 8, "truncated doubles");
    Ok(std::array::from_fn(|_| c.get_f64()))
}

fn read_lp_vec3(c: &mut Cursor<&[u8]>) -> Result<[f64; 3]> {
    ensure!(c.has_remaining(), "truncated LpVec3");
    let b0 = c.get_u8();
    if b0 == 0 {
        return Ok([0.0; 3]);
    }
    ensure!(c.remaining() >= 5, "truncated LpVec3");
    let b1 = c.get_u8();
    let rest = u64::from(c.get_u32());
    let packed = (rest << 16) | (u64::from(b1) << 8) | u64::from(b0);
    let mut scale = u64::from(b0 & 3);
    if b0 & 4 != 0 {
        scale |= u64::from(read_varint(c)? as u32) << 2;
    }
    let unpack = |v: u64| ((v & 0x7FFF) as f64).min(32766.0) * 2.0 / 32766.0 - 1.0;
    let s = scale as f64;
    Ok([
        unpack(packed >> 3) * s,
        unpack(packed >> 18) * s,
        unpack(packed >> 33) * s,
    ])
}

pub(super) struct Link {
    backend: crate::translation::Backend,
    inbound: std::collections::VecDeque<BytesMut>,
}

type SharedLink = Option<Arc<Mutex<Link>>>;

impl Link {
    fn lock(link: &Arc<Mutex<Link>>) -> std::sync::MutexGuard<'_, Link> {
        link.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn outgoing(link: &Arc<Mutex<Link>>, p: &[u8]) -> Result<Vec<BytesMut>> {
        let mut l = Self::lock(link);
        let frames = l.backend.translate(p, false)?;
        l.inbound.extend(frames.client);
        l.inbound.extend(frames.deferred);
        Ok(frames.server)
    }
    fn incoming(link: &Arc<Mutex<Link>>, p: &[u8]) -> Result<Vec<BytesMut>> {
        let mut l = Self::lock(link);
        let frames = l.backend.translate(p, true)?;
        l.inbound.extend(frames.client);
        l.inbound.extend(frames.deferred);
        Ok(frames.server)
    }
    fn take(link: &SharedLink) -> Vec<BytesMut> {
        match link {
            Some(l) => Self::lock(l).inbound.drain(..).collect(),
            None => Vec::new(),
        }
    }
}

struct Conn {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: BufWriter<tokio::net::tcp::OwnedWriteHalf>,
    compression: i32,
    link: SharedLink,
}

impl Conn {
    async fn send(&mut self, p: &[u8]) -> Result<()> {
        match &self.link {
            Some(link) => {
                for frame in Link::outgoing(link, p)? {
                    send(&mut self.writer, &frame, self.compression).await?;
                }
                Ok(())
            }
            None => send(&mut self.writer, p, self.compression).await,
        }
    }
}

fn login_start(protocol: i32, name: &str) -> BytesMut {
    crate::versions::login_start(protocol, name)
}

struct State {
    follow: super::follow::Follow,
    owner: String,
    bot: String,
    auth: super::settings::Settings,
    registered: bool,
    logged_in: bool,
    dialogs: super::dialog::Tracker,
    protocol: i32,
    server: String,
    entity: i32,
    game_mode: i32,
    flying: bool,
    flying_speed: f32,
    rot: [f32; 2],
    body: Body,
    entities: Entities,
    colliders: Vec<Collider>,
    elytra_id: i32,
    effect_ids: [Option<u32>; 5],
    blind: bool,
    items: ItemIds,
    food: i32,
    may_fly: bool,
    air: i32,
    surfacing: bool,
    server_using_item: bool,
    nav: Nav,
    border: Border,
    pistons: Vec<PistonPush>,
    rocket: Option<i32>,
    rocket_wait: u8,
    rocket_cooldown: u8,
    riptide: Option<(u8, u8)>,
    riptide_cooldown: u8,
    glide_requested: bool,
    spawned: bool,
    loaded_sent: bool,
    dead: bool,
    world: Option<Arc<World>>,
    dimension: String,
    held: HashSet<(i32, i32)>,
    ticks_since_pos: u32,
    last_sent: [f64; 3],
    last_rot: [f32; 2],
    last_flags: Option<u8>,
    last_input: Option<u8>,
    sprinting: bool,
    sequence: i32,
    inventory: super::inventory::Inventory,
    open_container: i32,
    container_states: HashMap<i32, i32>,
}

impl State {
    fn release_all(&mut self) {
        if let Some(w) = &self.world {
            for pos in self.held.drain() {
                w.release(pos);
            }
        }
        self.held.clear();
    }

    fn enter_dimension(&mut self, dimension: String, col: &Collision) {
        self.release_all();
        let key = format!("{}|{}|{}", self.server, self.protocol, dimension);
        self.world = Some(World::shared(key, col.global_bits()));
        self.dimension = dimension;
        self.spawned = false;
        self.entities = Entities::default();
        self.colliders.clear();
        self.glide_requested = false;
        self.body.vel = [0.0; 3];
        self.body.reset_contacts();
        self.nav = Nav::default();
        self.border = Border::default();
        self.pistons.clear();
        self.rocket = None;
        self.riptide = None;
    }
}

#[derive(Clone)]
struct ItemIds {
    leather_boots: i32,
    firework: i32,
    trident: i32,
    firework_entity: i32,
    pistons: [i32; 2],
    components: super::inventory::ComponentIds,
}

impl ItemIds {
    fn get(protocol: i32) -> Result<Self> {
        use super::inventory::ComponentKind as K;
        let t = pumbo_data::tables(ProtocolVersion(protocol))?;
        let id = |registry: &str, name: &str| {
            t.registry(registry)
                .and_then(|r| r.id(name))
                .map_or(-1, |id| id as i32)
        };
        let mut components = super::inventory::ComponentIds::default();
        for (name, kind) in [
            ("max_damage", K::VarInt),
            ("damage", K::VarInt),
            ("repair_cost", K::VarInt),
            ("rarity", K::VarInt),
            ("unbreakable", K::Unit),
            ("enchantment_glint_override", K::Bool),
            ("custom_name", K::Text),
            ("item_name", K::Text),
            ("enchantments", K::Enchantments),
            ("tooltip_display", K::TooltipDisplay),
        ] {
            if let Some(i) = t.registry("data_component_type").and_then(|r| r.id(name)) {
                components.kinds.insert(i as i32, kind);
            }
        }
        components.riptide = pumbo_data::synced(ProtocolVersion(protocol))
            .ok()
            .flatten()
            .and_then(|s| s.registry("enchantment"))
            .and_then(|r| {
                r.entries
                    .iter()
                    .position(|e| pumbo_data::short_name(e) == "riptide")
            })
            .map(|i| i as i32);
        Ok(Self {
            leather_boots: id("item", "leather_boots"),
            firework: id("item", "firework_rocket"),
            trident: id("item", "trident"),
            firework_entity: id("entity_type", "firework_rocket"),
            pistons: ["piston", "sticky_piston"].map(|name| {
                t.blocks
                    .iter()
                    .position(|b| pumbo_data::short_name(&b.name) == name)
                    .map_or(-1, |i| i as i32)
            }),
            components,
        })
    }
}

#[derive(Default)]
struct Nav {
    path: Vec<[i32; 3]>,
    index: usize,
    complete: bool,
    goal: Option<[f64; 3]>,
    age: u32,
    best: f64,
    stalled: u32,
}

struct Border {
    center: [f64; 2],
    from: f64,
    to: f64,
    start: std::time::Instant,
    duration: std::time::Duration,
}

impl Default for Border {
    fn default() -> Self {
        Self {
            center: [0.0; 2],
            from: 59_999_968.0,
            to: 59_999_968.0,
            start: std::time::Instant::now(),
            duration: std::time::Duration::ZERO,
        }
    }
}

impl Border {
    fn bounds(&self) -> Option<[f64; 4]> {
        let t = if self.duration.is_zero() {
            1.0
        } else {
            (self.start.elapsed().as_secs_f64() / self.duration.as_secs_f64()).min(1.0)
        };
        let size = self.from + (self.to - self.from) * t;
        if size >= 59_999_968.0 {
            return None;
        }
        let half = size / 2.0;
        let limit = 29_999_984.0;
        let [x, z] = self.center;
        Some([
            (x - half).max(-limit),
            (z - half).max(-limit),
            (x + half).min(limit),
            (z + half).min(limit),
        ])
    }

    fn lerp(&mut self, from: f64, to: f64, millis: i64) {
        self.from = from;
        self.to = to;
        self.start = std::time::Instant::now();
        self.duration = std::time::Duration::from_millis(millis.max(0) as u64);
    }
}

struct PistonPush {
    origin: [i32; 3],
    dir: [i32; 3],
    blocks: i32,
    progress: u8,
}

impl Drop for State {
    fn drop(&mut self) {
        self.release_all();
    }
}

fn spawn_info(c: &mut Cursor<&[u8]>, protocol: i32) -> Result<(String, i32)> {
    read_varint(c)?;
    let dimension = read_string(c, 32767)?;
    ensure!(c.remaining() >= 8, "truncated spawn info");
    c.advance(8);
    let mode = if protocol >= 777 {
        let m = read_varint(c)?;
        read_varint(c)?;
        m
    } else {
        ensure!(c.remaining() >= 2, "truncated spawn info");
        let m = i32::from(c.get_u8());
        c.advance(1);
        m
    };
    Ok((dimension, mode))
}

fn update_movement_attributes(
    c: &mut Cursor<&[u8]>,
    protocol: i32,
    entity: i32,
    entities: &mut Entities,
    body: &mut Body,
) -> Result<()> {
    let target = read_varint(c)?;
    let local = target == entity;
    if !local && !entities.tracks(target) {
        return Ok(());
    }
    let tables = pumbo_data::tables(ProtocolVersion(protocol))?;
    let registry = tables
        .registry("attribute")
        .context("no attribute registry")?;
    let count = read_varint(c)?;
    ensure!(
        count >= 0 && count as usize <= c.remaining() / 10,
        "invalid attribute count"
    );
    for _ in 0..count {
        let id = read_varint(c)?;
        ensure!(c.remaining() >= 8, "truncated attribute base");
        let base = c.get_f64();
        let name = registry.name(id as u32);
        let count = read_varint(c)?;
        ensure!(
            count >= 0 && count as usize <= c.remaining() / 10,
            "invalid modifier count"
        );
        let (mut add, mut multiply_base, mut multiply_total) = (0.0, 0.0, 1.0);
        for _ in 0..count {
            let modifier = read_string(c, 32767)?;
            ensure!(c.remaining() >= 9, "truncated attribute modifier");
            let amount = c.get_f64();
            let operation = c.get_u8();
            if name == Some("minecraft:movement_speed")
                && matches!(modifier.as_str(), "sprinting" | "minecraft:sprinting")
            {
                continue;
            }
            match operation {
                0 => add += amount,
                1 => multiply_base += amount,
                2 => multiply_total *= 1.0 + amount,
                _ => {}
            }
        }
        let value = (base + add) * (1.0 + multiply_base) * multiply_total;
        if value.is_nan() {
            continue;
        }
        if local {
            if let Some(name) = name {
                body.set_attribute(name, base, value);
            }
        } else if name == Some("minecraft:scale") {
            entities.set_scale(target, value.clamp(0.0625, 16.0) as f32);
        }
    }
    Ok(())
}

pub async fn run(
    name: String,
    host: String,
    port: u16,
    protocol: i32,
    status: Arc<Mutex<BotStatus>>,
    control: &mut super::control::ClientControl,
    auth: super::settings::Settings,
    route: &mut Option<super::proxy::Endpoint>,
) -> Result<()> {
    let wire = protocol;
    let (protocol, link): (i32, SharedLink) = if Ids::get(wire).is_ok() {
        (wire, None)
    } else {
        let backend = crate::translation::Backend::for_protocol(wire)?
            .with_context(|| format!("боты не поддерживают протокол {wire}"))?;
        (
            crate::versions::CLIENT_PROTOCOL,
            Some(Arc::new(Mutex::new(Link {
                backend,
                inbound: Default::default(),
            }))),
        )
    };
    let ids = Ids::get(protocol)?;
    let col = Collision::get(protocol)?;
    let elytra_id = pumbo_data::tables(ProtocolVersion(protocol))?
        .registry("item")
        .and_then(|registry| registry.id("elytra"))
        .context("no elytra item id")? as i32;
    let effect_ids = {
        let effects = pumbo_data::tables(ProtocolVersion(protocol))?.registry("mob_effect");
        [
            "jump_boost",
            "levitation",
            "slow_falling",
            "dolphins_grace",
            "blindness",
        ]
        .map(|name| effects.and_then(|r| r.id(name)))
    };
    let items = ItemIds::get(protocol)?;
    let set = |s: BotStatus| *status.lock().unwrap_or_else(|e| e.into_inner()) = s;

    tracing::info!(bot = %name, server = %format!("{host}:{port}"), protocol, proxy = auth.use_proxy, "бот: подключаюсь");
    let stream = super::proxy::connect(&host, port, auth.use_proxy, route).await?;
    stream.set_nodelay(true)?;
    tracing::info!(bot = %name, "бот: TCP соединение установлено");

    let server = format!("{host}:{port}");
    let (r, w) = stream.into_split();
    let mut conn = Conn {
        reader: BufReader::with_capacity(4096, r),
        writer: BufWriter::with_capacity(1024, w),
        compression: -1,
        link: None,
    };

    let mut b = packet(0);
    write_varint(&mut b, wire);
    write_string(&mut b, &host);
    b.put_u16(port);
    write_varint(&mut b, 2);
    conn.send(&b).await?;
    conn.send(&login_start(wire, &name)).await?;
    conn.writer.flush().await?;
    timeout(Duration::from_secs(20), async {
        loop {
            let p = read_packet(&mut conn.reader, conn.compression).await?;
            let mut c = Cursor::new(p.as_ref());
            let pid = read_varint(&mut c)?;
            if pid == ids.login_disconnect {
                bail!(
                    "вход отклонён: {}",
                    login_reason(&read_string(&mut c, 262144)?)
                );
            } else if pid == ids.login_hello {
                bail!("сервер в online-mode, боты работают только с offline-mode");
            } else if pid == ids.login_compression {
                conn.compression = read_varint(&mut c)?;
            } else if pid == ids.login_query {
                let mut b = packet(ids.s_login_query);
                write_varint(&mut b, read_varint(&mut c)?);
                b.put_u8(0);
                conn.send(&b).await?;
            } else if pid == ids.login_cookie {
                let mut b = packet(ids.s_login_cookie);
                write_string(&mut b, &read_string(&mut c, 32767)?);
                b.put_u8(0);
                conn.send(&b).await?;
            } else if pid == ids.login_finished {
                if wire >= 764 {
                    conn.send(&packet(ids.s_login_ack)).await?;
                }
                conn.writer.flush().await?;
                return Ok(());
            }
            conn.writer.flush().await?;
        }
    })
    .await
    .context("тайм-аут входа")??;
    tracing::info!(bot = %name, "бот: вход (login) выполнен");

    let mut st = State {
        follow: control.follow.clone(),
        owner: control.owner.clone(),
        bot: name,
        auth,
        registered: false,
        logged_in: false,
        dialogs: Default::default(),
        protocol,
        server,
        entity: 0,
        game_mode: 0,
        flying: false,
        flying_speed: 0.05,
        rot: [0.0; 2],
        body: Body::default(),
        entities: Entities::default(),
        colliders: Vec::new(),
        elytra_id,
        effect_ids,
        blind: false,
        items: items.clone(),
        food: 20,
        may_fly: false,
        air: 300,
        surfacing: false,
        server_using_item: false,
        nav: Nav::default(),
        border: Border::default(),
        pistons: Vec::new(),
        rocket: None,
        rocket_wait: 0,
        rocket_cooldown: 0,
        riptide: None,
        riptide_cooldown: 0,
        glide_requested: false,
        spawned: false,
        loaded_sent: false,
        dead: false,
        world: None,
        dimension: String::new(),
        held: HashSet::new(),
        ticks_since_pos: 0,
        last_sent: [f64::NAN; 3],
        last_rot: [f32::NAN; 2],
        last_flags: None,
        last_input: None,
        sprinting: false,
        sequence: 0,
        inventory: super::inventory::Inventory::with_components(items.components.clone()),
        open_container: 0,
        container_states: HashMap::new(),
    };
    let mut play = false;
    conn.link = link.clone();
    configuration_start(&mut conn, ids).await?;
    set(BotStatus::Configuring);

    let mut ticker = interval(Duration::from_millis(50));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let compression = conn.compression;
    let Conn {
        mut reader,
        mut writer,
        ..
    } = conn;
    let mut out = Out {
        writer: &mut writer,
        compression,
        link: link.clone(),
    };
    let mut next = Box::pin(read_packet(&mut reader, compression));
    let mut pending_chat: Option<super::control::ChatJob> = None;
    loop {
        tokio::select! {
            p = &mut next => {
                let p = p?;
                drop(next);
                next = Box::pin(read_packet(&mut reader, compression));
                let mut batch = match &link {
                    Some(l) => {
                        for frame in Link::incoming(l, &p)? {
                            out.send_wire(&frame).await?;
                        }
                        Link::take(&link)
                    }
                    None => vec![p],
                };
                while !batch.is_empty() {
                for p in std::mem::take(&mut batch) {
                if play {
                    match on_play(&p, ids, col, &mut st, &mut out).await? {
                        PlayEvent::None => {}
                        PlayEvent::Spawned => {
                            control.spawn(&st.bot);
                            set(BotStatus::Online);
                            tracing::info!(bot = %st.bot, server = %st.server, "бот: началась игровая фаза");
                        }
                        PlayEvent::Reconfigure => {
                            tracing::info!(bot = %st.bot, "бот: сервер отправил на переконфигурацию");
                            play = false;
                            st.release_all();
                            st.world = None;
                            st.entities = Entities::default();
                            st.colliders.clear();
                            pending_chat=None;
                            while control.chat.try_recv().is_ok() {}
                            while control.actions.try_recv().is_ok() {}
                            set(BotStatus::Configuring);
                        }
                    }
                } else if on_configuration(&p, ids, &mut st, &mut out).await? {
                    play = true;
                }
                }
                batch = Link::take(&link);
                }
            }
            _ = ticker.tick(), if play && st.spawned => {
                if let Ok(action) = control.actions.try_recv() {
                    perform_action(ids, &mut st, &mut out, action).await?;
                }
                if pending_chat.is_none() {pending_chat=control.chat.try_recv().ok();}
                if pending_chat.as_ref().is_some_and(|job|job.send_at<=std::time::Instant::now()) {
                    if let Some(job)=pending_chat.take() {
                        if job.expires_at>std::time::Instant::now() {out.send(&chat_packet(ids,&job.text)?).await?;}
                    }
                }
                tick(ids, col, &mut st, &mut out).await?;
                super::set_grounded(&st.bot, st.body.on_ground);
                for p in Link::take(&link) {
                    if play {
                        on_play(&p, ids, col, &mut st, &mut out).await?;
                    }
                }
            }
        }
        out.writer.flush().await?;
    }
}

fn chat_packet(ids: &Ids, text: &str) -> Result<BytesMut> {
    super::control::validate_chat(text)?;
    if let Some(command) = text.strip_prefix('/') {
        ensure!(!command.trim().is_empty(), "Empty command");
        let mut frame = packet(ids.sp_chat_command);
        write_string(&mut frame, command);
        return Ok(frame);
    }
    let mut frame = packet(ids.sp_chat);
    write_string(&mut frame, text);
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as i64;
    frame.put_i64(timestamp);
    frame.extend_from_slice(&uuid::Uuid::new_v4().as_bytes()[..8]);
    frame.put_u8(0);
    write_varint(&mut frame, 0);
    frame.extend_from_slice(&[0; 4]);
    Ok(frame)
}

struct Out<'a> {
    writer: &'a mut BufWriter<tokio::net::tcp::OwnedWriteHalf>,
    compression: i32,
    link: SharedLink,
}

impl Out<'_> {
    async fn send(&mut self, p: &[u8]) -> Result<()> {
        match &self.link {
            Some(link) => {
                for frame in Link::outgoing(link, p)? {
                    send(self.writer, &frame, self.compression).await?;
                }
                Ok(())
            }
            None => send(self.writer, p, self.compression).await,
        }
    }
    async fn send_wire(&mut self, p: &[u8]) -> Result<()> {
        send(self.writer, p, self.compression).await
    }
}

async fn configuration_start(conn: &mut Conn, ids: &Ids) -> Result<()> {
    let mut b = packet(ids.sc_custom_payload);
    write_string(&mut b, "minecraft:brand");
    write_string(&mut b, "vanilla");
    conn.send(&b).await?;
    let mut b = packet(ids.sc_information);
    write_string(&mut b, "ru_ru");
    b.put_u8(2);
    write_varint(&mut b, 0);
    b.put_u8(1);
    b.put_u8(0x7f);
    write_varint(&mut b, 1);
    b.put_u8(0);
    b.put_u8(1);
    write_varint(&mut b, 2);
    conn.send(&b).await?;
    conn.writer.flush().await?;
    Ok(())
}

async fn accept_pack(out: &mut Out<'_>, id: i32, c: &mut Cursor<&[u8]>) -> Result<()> {
    ensure!(c.remaining() >= 16, "truncated resource pack");
    let mut uuid = [0u8; 16];
    c.copy_to_slice(&mut uuid);
    for action in [3, 4, 0] {
        let mut b = packet(id);
        b.extend_from_slice(&uuid);
        write_varint(&mut b, action);
        out.send(&b).await?;
    }
    Ok(())
}

async fn on_configuration(p: &[u8], ids: &Ids, st: &mut State, out: &mut Out<'_>) -> Result<bool> {
    let mut c = Cursor::new(p);
    let pid = read_varint(&mut c)?;
    if pid == ids.c_finish {
        out.send(&packet(ids.sc_finish)).await?;
        return Ok(true);
    } else if pid == ids.c_disconnect {
        bail!("кик при конфигурации: {}", disconnect_reason(p));
    } else if pid == ids.c_keep_alive {
        let mut b = packet(ids.sc_keep_alive);
        b.extend_from_slice(&p[c.position() as usize..]);
        out.send(&b).await?;
    } else if pid == ids.c_ping {
        let mut b = packet(ids.sc_pong);
        b.extend_from_slice(&p[c.position() as usize..]);
        out.send(&b).await?;
    } else if pid == ids.c_known_packs {
        let mut b = packet(ids.sc_known_packs);
        let n = read_varint(&mut c)?;
        ensure!((0..=64).contains(&n), "too many known packs");
        b.extend_from_slice(&p[c.position() as usize - varint_len(n)..]);
        out.send(&b).await?;
    } else if pid == ids.c_show_dialog {
        if let Some(dialog) = st.auth.auto_register.then(|| super::dialog::parse_show_dialog(&p[c.position() as usize..], false)).flatten() {
            if let Some(super::dialog::Reply::Custom { id, payload }) = st.dialogs.handle(&dialog, &st.auth.password, &st.bot) {
                out.send(&super::dialog::custom_click(ids.sc_custom_click, &id, payload.as_ref())).await?;
            }
        }
    } else if pid == ids.c_code_of_conduct {
        out.send(&packet(ids.sc_accept_conduct)).await?;
    } else if pid == ids.c_pack_push {
        accept_pack(out, ids.sc_pack, &mut c).await?;
    } else if pid == ids.c_cookie {
        let mut b = packet(ids.sc_cookie);
        write_string(&mut b, &read_string(&mut c, 32767)?);
        b.put_u8(0);
        out.send(&b).await?;
    }
    Ok(false)
}

fn varint_len(n: i32) -> usize {
    let mut b = BytesMut::new();
    write_varint(&mut b, n);
    b.len()
}

enum PlayEvent {
    None,
    Spawned,
    Reconfigure,
}

fn observe_container_state(st: &mut State, payload: &[u8]) -> Result<()> {
    let mut c = Cursor::new(payload);
    let container = read_varint(&mut c)?;
    let state = read_varint(&mut c)?;
    st.container_states.insert(container, state);
    Ok(())
}

async fn on_play(
    p: &[u8],
    ids: &Ids,
    col: &Collision,
    st: &mut State,
    out: &mut Out<'_>,
) -> Result<PlayEvent> {
    let mut c = Cursor::new(p);
    let pid = read_varint(&mut c)?;
    let rest = |c: &Cursor<&[u8]>| &p[c.position() as usize..];
    if pid == ids.p_map_data {
        if let Err(e) = super::manual_map::capture(&st.owner, &st.server, &st.bot, rest(&c)) {
            tracing::warn!(bot = st.bot, "map data ignored: {e:#}");
        }
    } else if pid == ids.p_container_slot {
        observe_container_state(st, rest(&c))?;
        if let Err(e) = st.inventory.set_slot(rest(&c)) {
            tracing::debug!(bot = st.bot, "inventory slot ignored: {e}");
        }
    } else if pid == ids.p_player_inventory {
        if let Err(e) = st.inventory.set_player_inventory(rest(&c)) {
            tracing::debug!(bot = st.bot, "player inventory slot ignored: {e}");
        }
    } else if pid == ids.p_container_content {
        observe_container_state(st, rest(&c))?;
        if let Err(e) = st.inventory.set_content(rest(&c)) {
            tracing::trace!(bot = st.bot, "full inventory mirror deferred: {e}");
        }
    } else if pid == ids.p_open_screen {
        st.open_container = read_varint(&mut c)?;
        st.container_states.remove(&st.open_container);
    } else if pid == ids.p_container_close {
        let container = read_varint(&mut c)?;
        st.container_states.remove(&container);
        if st.open_container == container {
            st.open_container = 0;
        }
    } else if pid == ids.p_held_slot {
        ensure!(c.has_remaining(), "truncated held slot");
        let slot = c.get_u8();
        if slot < 9 {
            st.inventory.selected = slot;
        }
    } else if pid == ids.p_block_changed_ack {
        st.sequence = read_varint(&mut c)?;
    } else if pid == ids.p_add_entity {
        if st.rocket_wait > 0 {
            let mut peek = c.clone();
            let id = read_varint(&mut peek)?;
            ensure!(peek.remaining() >= 16, "truncated entity UUID");
            peek.advance(16);
            let kind = read_varint(&mut peek)?;
            let pos: [f64; 3] = get_f64s(&mut peek)?;
            let near = pos
                .iter()
                .zip(st.body.pos)
                .all(|(a, b)| (a - b).abs() < 4.0);
            if kind == st.items.firework_entity && near {
                st.rocket = Some(id);
                st.rocket_wait = 0;
            }
        }
        st.entities.spawn(&mut c, st.protocol)?;
    } else if pid == ids.p_move_entity || pid == ids.p_move_entity_rot {
        st.entities
            .movement(&mut c, st.protocol, Movement::Relative)?;
    } else if pid == ids.p_sync_entity {
        st.entities.movement(&mut c, st.protocol, Movement::Sync)?;
    } else if pid == ids.p_teleport_entity {
        st.entities
            .movement(&mut c, st.protocol, Movement::Teleport)?;
    } else if pid == ids.p_remove_entities {
        if let Some(rocket) = st.rocket {
            let mut peek = c.clone();
            let count = read_varint(&mut peek)?.max(0);
            for _ in 0..count {
                if read_varint(&mut peek)? == rocket {
                    st.rocket = None;
                }
            }
        }
        st.entities.remove(&mut c)?;
    } else if pid == ids.p_passengers {
        st.entities.set_passengers(&mut c)?;
    } else if pid == ids.p_entity_data {
        if let Some(data) = st.entities.metadata(&mut c, st.entity)? {
            if let Some(flags) = data.flags {
                st.body.gliding = flags & 0x80 != 0;
            }
            if let Some(pose) = data.pose {
                st.body.pose = pose;
            }
            if let Some(no_gravity) = data.no_gravity {
                st.body.no_gravity = no_gravity;
            }
            if let Some(air) = data.air {
                st.air = air;
            }
            if let Some(flags) = data.living_flags {
                st.server_using_item = flags & 1 != 0;
                st.body.spin_attack = flags & 4 != 0;
            }
        }
    } else if pid == ids.p_player_chat || pid == ids.p_disguised_chat {
        if let Some(message) = incoming_chat(rest(&c), pid == ids.p_player_chat) {
            super::bot_chat(&st.owner, &st.bot, super::chat_feed::Text::Legacy(message));
        }
    } else if pid == ids.p_system_chat {
        let tag = crate::protocol::nbt::read(&mut c).ok().flatten();
        let message = tag.as_ref().map(crate::protocol::plain).unwrap_or_default();
        if c.remaining() == 1 && c.get_u8() == 0 {
            if let Some(tag) = tag {
                super::bot_chat(&st.owner, &st.bot, super::chat_feed::Text::Component(tag));
            }
        }
        if !st.auth.auto_register {
            return Ok(PlayEvent::None);
        }
        let message = message.to_lowercase();
        let command = if message.contains("/register") && !st.registered {
            st.registered = true;
            Some(format!(
                "register {} {}",
                st.auth.password, st.auth.password
            ))
        } else if message.contains("/login") && !st.logged_in {
            st.logged_in = true;
            Some(format!("login {}", st.auth.password))
        } else {
            None
        };
        if let Some(command) = command {
            let mut b = packet(ids.sp_chat_command);
            write_string(&mut b, &command);
            out.send(&b).await?;
        }
    } else if pid == ids.p_show_dialog {
        if !st.auth.auto_register {
            return Ok(PlayEvent::None);
        }
        let Some(dialog) = super::dialog::parse_show_dialog(rest(&c), true) else {
            return Ok(PlayEvent::None);
        };
        match st.dialogs.handle(&dialog, &st.auth.password, &st.bot) {
            Some(super::dialog::Reply::Custom { id, payload }) => {
                out.send(&super::dialog::custom_click(ids.sp_custom_click, &id, payload.as_ref()))
                    .await?;
            }
            Some(super::dialog::Reply::Command(command)) => {
                let mut b = packet(ids.sp_chat_command);
                write_string(&mut b, &command);
                out.send(&b).await?;
            }
            None => {}
        }
    } else if pid == ids.p_keep_alive {
        let mut b = packet(ids.sp_keep_alive);
        b.extend_from_slice(rest(&c));
        out.send(&b).await?;
    } else if pid == ids.p_ping {
        let mut b = packet(ids.sp_pong);
        b.extend_from_slice(rest(&c));
        out.send(&b).await?;
    } else if pid == ids.p_chunk {
        ensure!(c.remaining() >= 8, "truncated chunk");
        let pos = (c.get_i32(), c.get_i32());
        let Some(world) = st.world.clone() else {
            return Ok(PlayEvent::None);
        };
        let resent = st.held.contains(&pos);
        if !resent && world.hold_existing(pos) {
            st.held.insert(pos);
            return Ok(PlayEvent::None);
        }

        let n = read_varint(&mut c)?;
        ensure!((0..=16).contains(&n), "heightmap count {n}");
        for _ in 0..n {
            read_varint(&mut c)?;
            let longs = read_varint(&mut c)?;
            ensure!(
                longs >= 0 && c.remaining() >= longs as usize * 8,
                "truncated heightmap"
            );
            c.advance(longs as usize * 8);
        }
        let len = read_varint(&mut c)?;
        ensure!(
            len >= 0 && c.remaining() >= len as usize,
            "truncated chunk data"
        );
        let start = c.position() as usize;
        let sections = parse_sections(&p[start..start + len as usize], st.protocol)?;
        world.insert(pos, sections, !resent);
        st.held.insert(pos);
    } else if pid == ids.p_forget_chunk {
        ensure!(c.remaining() >= 8, "truncated forget");
        let v = c.get_i64();
        let pos = (v as i32, (v >> 32) as i32);
        if st.held.remove(&pos) {
            if let Some(w) = &st.world {
                w.release(pos);
            }
        }
    } else if pid == ids.p_batch_finished {
        let mut b = packet(ids.sp_batch_received);
        b.put_f32(10.0);
        out.send(&b).await?;
    } else if pid == ids.p_block_update {
        ensure!(c.remaining() >= 8, "truncated block update");
        let v = c.get_i64();
        let (x, y, z) = (
            (v >> 38) as i32,
            (v << 52 >> 52) as i32,
            (v << 26 >> 38) as i32,
        );
        let state = read_varint(&mut c)? as u32;
        if let Some(w) = &st.world {
            let i = (((y & 15) * 16 + (z & 15)) * 16 + (x & 15)) as usize;
            w.set_blocks(x >> 4, y >> 4, z >> 4, &[(i, state)]);
        }
    } else if pid == ids.p_section_update {
        ensure!(c.remaining() >= 8, "truncated section update");
        let s = c.get_i64();
        let (sx, sy, sz) = (
            (s >> 42) as i32,
            (s << 44 >> 44) as i32,
            (s << 22 >> 42) as i32,
        );
        let n = read_varint(&mut c)?;
        ensure!((0..=4096).contains(&n), "section update size");
        let mut changes = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let e = read_varlong(&mut c)? as u64;
            let (lx, lz, ly) = ((e >> 8) & 15, (e >> 4) & 15, e & 15);
            changes.push((((ly * 16 + lz) * 16 + lx) as usize, (e >> 12) as u32));
        }
        if let Some(w) = &st.world {
            w.set_blocks(sx, sy, sz, &changes);
        }
    } else if pid == ids.p_login {
        ensure!(c.remaining() >= 5, "truncated login");
        st.entity = c.get_i32();
        c.advance(1);
        let n = read_varint(&mut c)?;
        ensure!((0..=1024).contains(&n), "dimension count");
        for _ in 0..n {
            read_string(&mut c, 32767)?;
        }
        for _ in 0..3 {
            read_varint(&mut c)?;
        }
        ensure!(c.remaining() >= 3, "truncated login");
        c.advance(3);
        let (dimension, mode) = spawn_info(&mut c, st.protocol)?;
        st.body = Body::default();
        st.game_mode = mode;
        st.enter_dimension(dimension, col);
        st.loaded_sent = false;
    } else if pid == ids.p_respawn {
        let (dimension, mode) = spawn_info(&mut c, st.protocol)?;
        let flags = c.get_ref().last().copied().unwrap_or_default();
        st.body.respawn_attributes(flags & 1 != 0);
        st.body.effects = physics::Effects::default();
        st.blind = false;
        st.air = 300;
        if flags & 2 == 0 {
            st.body.reset_pose();
        }
        st.glide_requested = false;
        st.game_mode = mode;
        st.dead = false;
        if dimension != st.dimension {
            st.enter_dimension(dimension, col);
        }
        st.spawned = false;
        st.loaded_sent = false;
    } else if pid == ids.p_position {
        let teleport = read_varint(&mut c)?;
        let pos: [f64; 3] = get_f64s(&mut c)?;
        let vel: [f64; 3] = get_f64s(&mut c)?;
        ensure!(c.remaining() >= 12, "truncated position");
        let rot = [c.get_f32(), c.get_f32()];
        let flags = c.get_i32();
        for i in 0..3 {
            st.body.pos[i] = if flags & (1 << i) != 0 {
                st.body.pos[i] + pos[i]
            } else {
                pos[i]
            };
            st.body.vel[i] = if flags & (1 << (5 + i)) != 0 {
                st.body.vel[i] + vel[i]
            } else {
                vel[i]
            };
        }
        st.body.reset_contacts();
        for (i, (r, new)) in st.rot.iter_mut().zip(rot).enumerate() {
            *r = if flags & (1 << (3 + i)) != 0 {
                *r + new
            } else {
                new
            };
        }
        let mut b = packet(ids.sp_accept_teleport);
        write_varint(&mut b, teleport);
        if st.protocol >= 777 {
            st.body.pos.iter().for_each(|v| b.put_f64(*v));
            st.rot.iter().for_each(|v| b.put_f32(*v));
        }
        out.send(&b).await?;
        let mut b = packet(ids.sp_move_pos_rot);
        st.body.pos.iter().for_each(|v| b.put_f64(*v));
        st.rot.iter().for_each(|v| b.put_f32(*v));
        b.put_u8(0);
        out.send(&b).await?;
        st.last_sent = st.body.pos;
        st.last_rot = st.rot;
        st.last_flags = Some(0);
        st.ticks_since_pos = 0;
        if !st.loaded_sent {
            st.loaded_sent = true;
            out.send(&packet(ids.sp_loaded)).await?;
        }
        if !st.spawned {
            st.spawned = true;
            return Ok(PlayEvent::Spawned);
        }
    } else if pid == ids.p_add_effect || pid == ids.p_remove_effect {
        if read_varint(&mut c)? == st.entity {
            let effect = u32::try_from(read_varint(&mut c)?).ok();
            let level = if pid == ids.p_add_effect {
                Some(read_varint(&mut c)?.clamp(0, 255) as u8)
            } else {
                None
            };
            let effects = &mut st.body.effects;
            match st.effect_ids.iter().position(|id| id.is_some() && *id == effect) {
                Some(0) => effects.jump_boost = level,
                Some(1) => effects.levitation = level,
                Some(2) => effects.slow_falling = level.is_some(),
                Some(3) => effects.dolphins_grace = level.is_some(),
                Some(4) => st.blind = level.is_some(),
                _ => {}
            }
        }
    } else if pid == ids.p_border_init {
        ensure!(c.remaining() >= 32, "truncated border");
        let [x, z, from, to]: [f64; 4] = std::array::from_fn(|_| c.get_f64());
        let millis = read_varlong(&mut c)?;
        st.border.center = [x, z];
        st.border.lerp(from, to, millis);
    } else if pid == ids.p_border_center {
        ensure!(c.remaining() >= 16, "truncated border center");
        st.border.center = [c.get_f64(), c.get_f64()];
    } else if pid == ids.p_border_lerp {
        ensure!(c.remaining() >= 16, "truncated border lerp");
        let (from, to) = (c.get_f64(), c.get_f64());
        let millis = read_varlong(&mut c)?;
        st.border.lerp(from, to, millis);
    } else if pid == ids.p_border_size {
        ensure!(c.remaining() >= 8, "truncated border size");
        let size = c.get_f64();
        st.border.lerp(size, size, 0);
    } else if pid == ids.p_block_event {
        ensure!(c.remaining() >= 10, "truncated block event");
        let packed = c.get_i64();
        let (action, param) = (c.get_u8(), c.get_u8());
        let block = read_varint(&mut c)?;
        let origin = [
            (packed >> 38) as i32,
            (packed << 52 >> 52) as i32,
            (packed << 26 >> 38) as i32,
        ];
        let near = origin
            .iter()
            .zip(st.body.pos)
            .all(|(&o, p)| (f64::from(o) - p).abs() < 16.0);
        if action == 0 && near && st.items.pistons.contains(&block) {
            let dir = match param {
                0 => [0, -1, 0],
                1 => [0, 1, 0],
                2 => [0, 0, -1],
                3 => [0, 0, 1],
                4 => [-1, 0, 0],
                _ => [1, 0, 0],
            };
            let blocks = st.world.as_ref().map_or(0, |w| {
                (1..=12)
                    .take_while(|k| {
                        let p = [0, 1, 2].map(|i| origin[i] + dir[i] * k);
                        w.block_state(p).is_some_and(|s| !col.boxes(s).is_empty())
                    })
                    .count() as i32
            });
            st.pistons.push(PistonPush {
                origin,
                dir,
                blocks,
                progress: 0,
            });
        }
    } else if pid == ids.p_motion {
        if read_varint(&mut c)? == st.entity {
            st.body.vel = read_lp_vec3(&mut c)?;
        }
    } else if pid == ids.p_explode {
        let _center: [f64; 3] = get_f64s(&mut c)?;
        ensure!(c.remaining() >= 9, "truncated explosion");
        c.advance(8);
        if c.get_u8() != 0 {
            let push: [f64; 3] = get_f64s(&mut c)?;
            for (v, p) in st.body.vel.iter_mut().zip(push) {
                *v += p;
            }
        }
    } else if pid == ids.p_health {
        ensure!(c.remaining() >= 4, "truncated health");
        let health = c.get_f32();
        if let Ok(food) = read_varint(&mut c) {
            st.food = food;
        }
        if health <= 0.0 && !st.dead {
            st.dead = true;
            let mut b = packet(ids.sp_client_command);
            write_varint(&mut b, 0);
            out.send(&b).await?;
        }
    } else if pid == ids.p_game_event {
        ensure!(c.remaining() >= 5, "truncated game event");
        if c.get_u8() == 3 {
            st.game_mode = c.get_f32() as i32;
        }
    } else if pid == ids.p_abilities {
        ensure!(c.remaining() >= 9, "truncated abilities");
        let flags = c.get_u8();
        st.flying = flags & 2 != 0;
        st.may_fly = flags & 4 != 0;
        let speed = c.get_f32();
        if speed.is_finite() && speed >= 0.0 {
            st.flying_speed = speed;
        }
    } else if pid == ids.p_attributes {
        update_movement_attributes(
            &mut c,
            st.protocol,
            st.entity,
            &mut st.entities,
            &mut st.body,
        )?;
    } else if pid == ids.p_pack_push {
        accept_pack(out, ids.sp_pack, &mut c).await?;
    } else if pid == ids.p_cookie {
        let mut b = packet(ids.sp_cookie);
        write_string(&mut b, &read_string(&mut c, 32767)?);
        b.put_u8(0);
        out.send(&b).await?;
    } else if pid == ids.p_start_config {
        out.send(&packet(ids.sp_config_ack)).await?;
        return Ok(PlayEvent::Reconfigure);
    } else if pid == ids.p_disconnect {
        let reason = disconnect_reason(p);
        let reason = crate::ui::errors::minecraft_reason(&reason)
            .map(str::to_string)
            .unwrap_or(reason);
        if super::is_shutdown_reason(&reason) || reason == "сервер выключается" {
            return Err(super::ServerShutdown.into());
        }
        tracing::info!("[{}] выбит: {}", st.bot, reason);
        bail!("кик в игровой фазе: {reason}");
    }
    Ok(PlayEvent::None)
}

async fn perform_action(
    ids: &Ids,
    st: &mut State,
    out: &mut Out<'_>,
    action: super::control::Action,
) -> Result<()> {
    use super::control::{Action, Hand};
    match action {
        Action::SelectSlot(slot) => {
            let mut b = packet(ids.sp_set_carried);
            b.put_i16(i16::from(slot));
            out.send(&b).await?;
            st.inventory.selected = slot;
        }
        Action::SwapOffhand => {
            let mut b = packet(ids.sp_player_action);
            write_varint(&mut b, if st.protocol >= 777 { 7 } else { 6 });
            b.put_i64(0);
            b.put_u8(0);
            write_varint(&mut b, 0);
            out.send(&b).await?;
        }
        Action::UseItem(hand) => {
            let mut b = packet(ids.sp_use_item);
            write_varint(&mut b, if hand == Hand::Main { 0 } else { 1 });
            write_varint(&mut b, st.sequence);
            b.put_f32(st.rot[0]);
            b.put_f32(st.rot[1]);
            out.send(&b).await?;
        }
        Action::Swing(hand) => {
            let mut b = packet(ids.sp_swing);
            if st.protocol < 777 {
                write_varint(&mut b, if hand == Hand::Main { 0 } else { 1 });
            }
            out.send(&b).await?;
        }
        Action::InventoryClick { slot, button, mode } => {
            let container = st.open_container;
            let state = st.container_states.get(&container).copied().unwrap_or(0);
            let mut b = packet(ids.sp_container_click);
            write_varint(&mut b, container);
            write_varint(&mut b, state);
            b.put_i16(slot);
            b.put_u8(button);
            write_varint(&mut b, i32::from(mode));
            write_varint(&mut b, 0);
            b.put_u8(0);
            out.send(&b).await?;
            st.container_states.insert(container, state.wrapping_add(1));
        }
        Action::MirrorClick(payload) => {
            let mut b = packet(ids.sp_container_click);
            b.extend_from_slice(&payload);
            out.send(&b).await?;
        }
        Action::Attack(entity) => {
            let mut b = packet(ids.sp_attack);
            write_varint(&mut b, entity);
            if st.protocol < 777 {
                write_varint(&mut b, 1);
                b.put_u8(0);
            }
            out.send(&b).await?;
        }
        Action::Interact(entity) => {
            let mut b = packet(ids.sp_interact);
            write_varint(&mut b, entity);
            write_varint(&mut b, 0);
            write_varint(&mut b, 0);
            b.put_u8(u8::from(st.last_input.is_some_and(|k| k & 32 != 0)));
            out.send(&b).await?;
        }
        Action::Drop(all) => {
            let status = match (all, st.protocol >= 777) {
                (true, true) => 4,
                (true, false) => 3,
                (false, true) => 5,
                (false, false) => 4,
            };
            let mut b = packet(ids.sp_player_action);
            write_varint(&mut b, status);
            b.put_i64(0);
            b.put_u8(0);
            write_varint(&mut b, 0);
            out.send(&b).await?;
        }
        Action::DropAll => {
            if st.open_container != 0 {
                let mut b = packet(ids.sp_container_close);
                write_varint(&mut b, st.open_container);
                out.send(&b).await?;
                st.open_container = 0;
            }
            let mut state = st.container_states.get(&0).copied().unwrap_or(0);
            for slot in 5i16..=45 {
                let mut b = packet(ids.sp_container_click);
                write_varint(&mut b, 0);
                write_varint(&mut b, state);
                b.put_i16(slot);
                b.put_u8(1);
                write_varint(&mut b, 4);
                write_varint(&mut b, 0);
                b.put_u8(0);
                out.send(&b).await?;
                state = state.wrapping_add(1);
            }
            st.container_states.insert(0, state);
        }
        Action::CloseWindow => {
            let mut b = packet(ids.sp_container_close);
            write_varint(&mut b, st.open_container);
            out.send(&b).await?;
            st.open_container = 0;
        }
    }
    Ok(())
}

async fn sync_input(
    ids: &Ids,
    st: &mut State,
    out: &mut Out<'_>,
    input: physics::Input,
) -> Result<()> {
    let sprinting = input.sprint && input.forward > 0.0 && !st.body.horizontal_collision;
    if st.sprinting != sprinting {
        let action = if sprinting {
            PlayerCommand::StartSprint
        } else {
            PlayerCommand::StopSprint
        };
        out.send(&player_command(ids, st.entity, action)).await?;
        st.sprinting = sprinting;
    }
    let mut keys = 0u8;
    if input.forward > 0.0 {
        keys |= 1;
    } else if input.forward < 0.0 {
        keys |= 2;
    }
    if input.strafe > 0.0 {
        keys |= 4;
    } else if input.strafe < 0.0 {
        keys |= 8;
    }
    if input.jump {
        keys |= 16;
    }
    if input.sneak {
        keys |= 32;
    }
    if input.sprint {
        keys |= 64;
    }
    if st.last_input != Some(keys) {
        let mut b = packet(ids.sp_player_input);
        b.put_u8(keys);
        out.send(&b).await?;
        st.last_input = Some(keys);
    }
    Ok(())
}

#[repr(i32)]
enum PlayerCommand {
    StartSprint = 1,
    StopSprint = 2,
    StartGlide = 6,
}

fn player_command(ids: &Ids, entity: i32, action: PlayerCommand) -> BytesMut {
    let mut b = packet(ids.sp_player_command);
    write_varint(&mut b, entity);
    write_varint(&mut b, action as i32);
    write_varint(&mut b, 0);
    b
}

fn plan_steps(
    st: &State,
    world: &World,
    col: &Collision,
    travel: physics::Travel<'_>,
    target: [f64; 3],
    input: &mut physics::Input,
) {
    const HORIZON: u32 = 8;
    let body = &st.body;
    if !body.on_ground || physics::water_contact(body, world, col).0 {
        return;
    }
    let walk_input = physics::Input {
        jump: false,
        ..*input
    };
    let jump_input = physics::Input {
        jump: true,
        ..*input
    };
    let walk = physics::forecast(body, world, col, walk_input, walk_input, travel, HORIZON);
    let jump = physics::forecast(body, world, col, jump_input, walk_input, travel, HORIZON);
    let already_in_lava = physics::in_lava(body, world, col);
    let score = |f: &physics::Forecast| {
        let pos = f.body.pos;
        if f.lava && !already_in_lava {
            return (f64::INFINITY, true);
        }
        let drop = (body.pos[1] - pos[1]).max(0.0)
            + physics::drop_below(world, col, pos, 24).unwrap_or(f64::INFINITY);
        let landing = body.pos[1] - drop;
        if drop > 3.5 && target[1] > landing + 2.0 {
            return (f64::INFINITY, false);
        }
        let d = (target[0] - pos[0]).hypot(target[2] - pos[2]) + 0.5 * (target[1] - pos[1]).max(0.0);
        (d, false)
    };
    let ((walk_score, walk_lava), (jump_score, jump_lava)) = (score(&walk), score(&jump));
    if walk_score.is_infinite() && jump_score.is_infinite() {
        if walk_lava || jump_lava {
            *input = physics::Input::default();
        } else {
            input.sneak = true;
            input.sprint = false;
            input.jump = false;
        }
        return;
    }
    input.jump = jump_score + 0.05 < walk_score;
}

fn node_center(n: [i32; 3]) -> [f64; 3] {
    [f64::from(n[0]) + 0.5, f64::from(n[1]), f64::from(n[2]) + 0.5]
}

fn steer_point(st: &mut State, world: &World, col: &Collision, goal: [f64; 3]) -> [f64; 3] {
    let pos = st.body.pos;
    let flat = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[2] - b[2]);
    if flat(pos, goal) < 2.5 && (goal[1] - pos[1]).abs() < 1.0 {
        st.nav = Nav::default();
        return goal;
    }
    let nav = &mut st.nav;
    nav.age += 1;
    let moved = nav.goal.is_none_or(|g| {
        let d: f64 = (0..3).map(|i| (g[i] - goal[i]).powi(2)).sum();
        d > 4.0
    });
    let off_path = nav
        .path
        .get(nav.index)
        .is_some_and(|&n| flat(pos, node_center(n)) > 3.5);
    if nav.path.is_empty() && nav.age < 20 && !moved {
        return goal;
    }
    if moved || off_path || nav.age >= 60 || nav.stalled >= 30 || nav.index >= nav.path.len() {
        *nav = Nav {
            goal: Some(goal),
            best: f64::INFINITY,
            ..Nav::default()
        };
        if let Some(path) = super::pathfind::find(world, col, pos, goal, 4000) {
            nav.path = path.nodes;
            nav.complete = path.complete;
        }
    }
    while let Some(&n) = nav.path.get(nav.index) {
        let c = node_center(n);
        let reached = flat(pos, c) < 0.45 && (pos[1] - c[1]).abs() < 1.1;
        let past = nav.path.get(nav.index + 1).is_some_and(|&next| {
            let next = node_center(next);
            next[1] == c[1] && flat(pos, next) < flat(c, next)
        });
        if reached || past {
            nav.index += 1;
            nav.best = f64::INFINITY;
            nav.stalled = 0;
        } else {
            break;
        }
    }
    let Some(&n) = nav.path.get(nav.index) else {
        return goal;
    };
    let c = node_center(n);
    let d = flat(pos, c) + (pos[1] - c[1]).abs();
    if d + 0.05 < nav.best {
        nav.best = d;
        nav.stalled = 0;
    } else {
        nav.stalled += 1;
    }
    c
}

fn select_hotbar(ids: &Ids, st: &mut State, slot: u8) -> BytesMut {
    let mut b = packet(ids.sp_set_carried);
    b.put_i16(i16::from(slot));
    st.inventory.selected = slot;
    b
}

fn use_main_hand(ids: &Ids, st: &mut State) -> BytesMut {
    st.sequence += 1;
    let mut b = packet(ids.sp_use_item);
    write_varint(&mut b, 0);
    write_varint(&mut b, st.sequence);
    b.put_f32(st.rot[0]);
    b.put_f32(st.rot[1]);
    b
}

fn release_use_item(ids: &Ids, st: &State) -> BytesMut {
    let mut b = packet(ids.sp_player_action);
    write_varint(&mut b, if st.protocol >= 777 { 6 } else { 5 });
    b.put_i64(0);
    b.put_u8(0);
    write_varint(&mut b, 0);
    b
}

fn apply_pistons(st: &mut State, world: &World, col: &Collision) {
    let mut pistons = std::mem::take(&mut st.pistons);
    for push in &mut pistons {
        push.progress += 1;
        let p = f64::from(push.progress) * 0.5;
        let axis = push.dir.iter().position(|&d| d != 0).unwrap_or(0);
        let sign = f64::from(push.dir[axis]);
        let o = push.origin.map(f64::from);
        let n = f64::from(push.blocks);
        let mut region = [o[0], o[1], o[2], o[0] + 1.0, o[1] + 1.0, o[2] + 1.0];
        if sign > 0.0 {
            region[axis] = o[axis] + p;
            region[axis + 3] = o[axis] + n + p + 1.0;
        } else {
            region[axis] = o[axis] - n - p;
            region[axis + 3] = o[axis] + 1.0 - p;
        }
        let size = physics_bounds(&st.body);
        let hit = (0..3).all(|i| size[i] < region[i + 3] && size[i + 3] > region[i]);
        if hit {
            let need = if sign > 0.0 {
                region[axis + 3] - size[axis] + 0.01
            } else {
                region[axis] - size[axis + 3] - 0.01
            };
            let mut delta = [0.0; 3];
            delta[axis] = need;
            physics::piston_push(&mut st.body, world, col, &st.colliders, delta);
        }
    }
    pistons.retain(|p| p.progress < 2);
    st.pistons = pistons;
}

fn physics_bounds(body: &Body) -> [f64; 6] {
    let pose = if body.gliding { 1 } else { body.pose };
    super::entities::bounds(
        body.pos,
        super::entities::player_size(pose).map(|d| d * body.attributes.scale),
    )
}

async fn tick(ids: &Ids, col: &Collision, st: &mut State, out: &mut Out<'_>) -> Result<()> {
    let Some(world) = st.world.clone() else {
        return Ok(());
    };

    st.rocket_wait = st.rocket_wait.saturating_sub(1);
    st.rocket_cooldown = st.rocket_cooldown.saturating_sub(1);
    st.riptide_cooldown = st.riptide_cooldown.saturating_sub(1);
    st.body.powder_walker = st
        .inventory
        .item(8)
        .is_some_and(|item| item.id == st.items.leather_boots);

    let mut input = physics::Input::default();
    let mut fly_vertical = None;
    let riding = st.entities.riding(st.entity);
    if riding && st.game_mode != 3 && !st.dead {
        if let Some(pos) = st.entities.vehicle_position(st.entity) {
            st.body.pos = pos;
        }
        st.body.vel = [0.0; 3];
        st.nav = Nav::default();
        if let Some(target) = super::follow::destination(&st.follow, &st.dimension) {
            let dx = target.position[0] - st.body.pos[0];
            let dz = target.position[2] - st.body.pos[2];
            if dx.hypot(dz) > 0.001 {
                st.rot[0] = (-dx).atan2(dz).to_degrees() as f32;
            }
        }
        sync_input(ids, st, out, input).await?;
        let mut b = packet(ids.sp_move_rot);
        st.rot.iter().for_each(|v| b.put_f32(*v));
        b.put_u8(0);
        out.send(&b).await?;
        st.last_rot = st.rot;
        st.last_sent = st.body.pos;
        out.send(&packet(ids.sp_tick_end)).await?;
        return Ok(());
    }
    if st.game_mode != 3 && !st.dead {
        let reach = st.body.vel.iter().map(|v| v.abs()).fold(0.0, f64::max)
            + st.body.attributes.speed * 1.3
            + f64::from(st.body.attributes.step_height)
            + 4.0;
        st.entities
            .colliders(st.entity, st.body.pos, reach, &mut st.colliders);
        apply_pistons(st, &world, col);
        let fast_lava = st.dimension == "minecraft:the_nether";
        let border = st.border.bounds();
        let (in_water, under_water) = physics::water_contact(&st.body, &world, col);
        let mut follow_distance = None;
        if let Some(target) = super::follow::destination(&st.follow, &st.dimension) {
            let goal = target.position;
            let distance = (goal[0] - st.body.pos[0]).hypot(goal[2] - st.body.pos[2]);
            let active = distance > target.tolerance && distance < target.range;
            let steer = if active && !st.flying && !st.body.gliding {
                steer_point(st, &world, col, goal)
            } else {
                goal
            };
            follow_distance = active.then_some(distance);
            let dx = steer[0] - st.body.pos[0];
            let dy = steer[1] - st.body.pos[1];
            let dz = steer[2] - st.body.pos[2];
            let flat = dx.hypot(dz);
            if flat > 0.001 && distance < target.range {
                st.rot[0] = (-dx).atan2(dz).to_degrees() as f32;
                st.rot[1] = ((-dy).atan2(flat).to_degrees() as f32).clamp(-90.0, 90.0);
            }
            if active {
                input.forward = 1.0;
                input.sprint = target.tolerance >= 1.0 && distance > 3.0;
                input.jump = st.body.horizontal_collision || steer[1] > st.body.pos[1] + 0.6;
                let block = |p: [f64; 3]| {
                    world
                        .block_state(p.map(|v| v.floor() as i32))
                        .map(|s| col.motion(s))
                };
                let here = block(st.body.pos);
                let below = block([st.body.pos[0], st.body.pos[1] - 0.5, st.body.pos[2]]);
                let scaffold = |m: Option<super::world::BlockMotion>| {
                    m.is_some_and(|m| {
                        matches!(m.shape_rule, super::world::ShapeRule::Scaffolding { .. })
                    })
                };
                if dy < -0.5 && (scaffold(here) || scaffold(below)) && flat < 0.6 {
                    input.sneak = true;
                    input.jump = false;
                } else if here.is_some_and(|m| m.climbable)
                    && !st.body.on_ground
                    && dy.abs() < 0.3
                    && flat < 0.6
                {
                    input.sneak = true;
                    input.jump = false;
                }
            } else if distance <= target.tolerance && target.tolerance < 1.0 {
                st.body.vel[0] *= 0.3;
                st.body.vel[2] *= 0.3;
            }
            if st.flying && distance < target.range {
                fly_vertical = Some(((goal[1] - st.body.pos[1]) * 0.2).clamp(-0.25, 0.25));
            }
            if !st.flying && input.forward > 0.0 {
                let travel = physics::Travel {
                    rotation: st.rot,
                    flight: None,
                    entities: &st.colliders,
                    fast_lava,
                    border,
                    rocket: false,
                };
                plan_steps(st, &world, col, travel, steer, &mut input);
            }
        }

        if under_water && st.air < 150 {
            st.surfacing = true;
        }
        if st.surfacing {
            if !under_water || st.air >= 300 {
                st.surfacing = false;
            } else {
                input = physics::Input {
                    jump: true,
                    ..physics::Input::default()
                };
                st.rot[1] = -90.0;
            }
        }

        if let Some((ticks, slot)) = st.riptide {
            let level = st.inventory.riptide(36 + i16::from(slot));
            let held = st.inventory.selected == slot && level > 0;
            if !held || !in_water {
                out.send(&release_use_item(ids, st)).await?;
                st.riptide = None;
            } else if ticks >= 10 {
                out.send(&release_use_item(ids, st)).await?;
                let strength = 1.5 + 0.75 * f32::from(level - 1);
                physics::riptide(&mut st.body, &world, col, &st.colliders, st.rot, strength);
                st.riptide = None;
                st.riptide_cooldown = 20;
            } else {
                st.riptide = Some((ticks + 1, slot));
            }
        } else if in_water
            && !st.surfacing
            && st.riptide_cooldown == 0
            && follow_distance.is_some_and(|d| d > 12.0)
        {
            let slot = (0..9u8).find(|&i| {
                let container = 36 + i16::from(i);
                st.inventory.item(container).is_some_and(|it| it.id == st.items.trident)
                    && st.inventory.riptide(container) > 0
            });
            if let Some(slot) = slot {
                if st.inventory.selected != slot {
                    let b = select_hotbar(ids, st, slot);
                    out.send(&b).await?;
                }
                st.rot[1] = st.rot[1].min(-20.0);
                let b = use_main_hand(ids, st);
                out.send(&b).await?;
                st.riptide = Some((0, slot));
            }
        }
        let using_item = st.riptide.is_some() || st.server_using_item;
        input.using_item = using_item;

        if st.body.gliding
            && st.rocket.is_none()
            && st.rocket_wait == 0
            && st.rocket_cooldown == 0
            && follow_distance.is_some_and(|d| d > 24.0)
            && st.body.vel.iter().map(|v| v * v).sum::<f64>() < 1.0
        {
            if let Some(slot) = st.inventory.hotbar_slot(st.items.firework) {
                if st.inventory.selected != slot {
                    let b = select_hotbar(ids, st, slot);
                    out.send(&b).await?;
                }
                let b = use_main_hand(ids, st);
                out.send(&b).await?;
                st.rocket_wait = 10;
                st.rocket_cooldown = 30;
            }
        }

        if st.flying {
            input.jump = false;
            input.sneak = false;
        }
        let may_sprint = (st.food > 6 || st.may_fly)
            && !st.blind
            && !using_item
            && !st.body.gliding
            && !input.sneak
            && !(st.body.moving_slowly() && !under_water)
            && (!in_water || under_water || st.body.swimming);
        if !may_sprint {
            input.sprint = false;
        }
        sync_input(ids, st, out, input).await?;
        input.sprint = st.sprinting;
        if st.body.on_ground {
            st.glide_requested = false;
        }
        if !st.flying
            && !st.glide_requested
            && input.forward > 0.0
            && st.body.vel[1] < -0.12
            && st
                .inventory
                .item(CHEST_CONTAINER_SLOT)
                .is_some_and(|item| item.id == st.elytra_id)
            && physics::can_start_gliding(&st.body, &world, col)
        {
            out.send(&player_command(ids, st.entity, PlayerCommand::StartGlide))
                .await?;
            st.glide_requested = true;
        }
        let flight = st.flying.then_some(physics::Flight {
            speed: st.flying_speed,
            vertical: fly_vertical,
        });
        let travel = physics::Travel {
            rotation: st.rot,
            flight,
            entities: &st.colliders,
            fast_lava,
            border,
            rocket: st.rocket.is_some(),
        };
        physics::tick(&mut st.body, &world, col, input, travel);
        let min_y = if world.chunk_count() > 0 { -64.0 } else { 0.0 };
        ensure!(st.body.pos[1] > min_y - 128.0, "упал в бездну");
    } else {
        sync_input(ids, st, out, input).await?;
    }

    st.ticks_since_pos += 1;
    let flags = u8::from(st.body.on_ground) | (u8::from(st.body.horizontal_collision) << 1);
    let moved = st.body.pos != st.last_sent;
    let rotated = st.rot != st.last_rot;
    let status_changed = st.last_flags != Some(flags);
    if moved || st.ticks_since_pos >= 20 {
        let mut b = packet(if rotated {
            ids.sp_move_pos_rot
        } else {
            ids.sp_move_pos
        });
        st.body.pos.iter().for_each(|v| b.put_f64(*v));
        if rotated {
            st.rot.iter().for_each(|v| b.put_f32(*v));
            st.last_rot = st.rot;
        }
        b.put_u8(flags);
        out.send(&b).await?;
        st.last_sent = st.body.pos;
        st.last_flags = Some(flags);
        st.ticks_since_pos = 0;
    } else if rotated {
        let mut b = packet(ids.sp_move_rot);
        st.rot.iter().for_each(|v| b.put_f32(*v));
        b.put_u8(flags);
        out.send(&b).await?;
        st.last_rot = st.rot;
        st.last_flags = Some(flags);
    } else if status_changed {
        let mut b = packet(ids.sp_move_status);
        b.put_u8(flags);
        out.send(&b).await?;
        st.last_flags = Some(flags);
    }
    out.send(&packet(ids.sp_tick_end)).await?;
    Ok(())
}

fn read_varlong(c: &mut Cursor<&[u8]>) -> Result<i64> {
    let mut n = 0u64;
    for shift in (0..70).step_by(7) {
        ensure!(c.has_remaining(), "truncated VarLong");
        let b = c.get_u8();
        n |= u64::from(b & 127) << shift;
        if b & 128 == 0 {
            return Ok(n as i64);
        }
    }
    bail!("VarLong overflow")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_and_commands_have_correct_distinct_wire_layouts() {
        for protocol in [774, 777] {
            let ids = Ids::get(protocol).unwrap();
            let frame = chat_packet(ids, "Привет  всем").unwrap();
            let mut r = Cursor::new(frame.as_ref());
            assert_eq!(read_varint(&mut r).unwrap(), ids.sp_chat);
            assert_eq!(read_string(&mut r, 1024).unwrap(), "Привет  всем");
            assert!(r.get_i64() > 0);
            r.advance(8);
            assert_eq!(r.get_u8(), 0);
            assert_eq!(read_varint(&mut r).unwrap(), 0);
            assert_eq!(&frame[r.position() as usize..], &[0; 4]);
            for (input, command) in [("/help", "help"), ("//wand", "/wand")] {
                let frame = chat_packet(ids, input).unwrap();
                let mut r = Cursor::new(frame.as_ref());
                assert_eq!(read_varint(&mut r).unwrap(), ids.sp_chat_command);
                assert_eq!(read_string(&mut r, 1024).unwrap(), command);
                assert!(!r.has_remaining());
            }
        }
    }

    #[test]
    fn packet_ids_resolve_for_both_versions() {
        let a = Ids::get(774).unwrap();
        let b = Ids::get(777).unwrap();
        assert_eq!((a.p_chunk, b.p_chunk), (44, 46));
        assert_eq!((a.sp_tick_end, b.sp_tick_end), (12, 13));
        assert_eq!((a.sp_container_click, b.sp_container_click), (17, 18));
        assert_eq!((a.sp_swing, b.sp_swing), (60, 46));
        assert!(Ids::get(769).is_err());
    }

    #[test]
    fn movement_attributes_keep_server_modifiers_and_predict_sprint_locally() {
        for protocol in [774, 777] {
            let tables = pumbo_data::tables(ProtocolVersion(protocol)).unwrap();
            let registry = tables.registry("attribute").unwrap();
            let mut data = BytesMut::new();
            write_varint(&mut data, 42);
            write_varint(&mut data, 2);
            write_varint(&mut data, registry.id("movement_speed").unwrap() as i32);
            data.put_f64(0.1);
            write_varint(&mut data, 4);
            for (name, amount, operation) in [
                ("minecraft:sprinting", 0.3, 2),
                ("minecraft:test_add", 0.05, 0),
                ("minecraft:test_base", 0.2, 1),
                ("minecraft:test_total", 0.5, 2),
            ] {
                write_string(&mut data, name);
                data.put_f64(amount);
                data.put_u8(operation);
            }
            write_varint(&mut data, registry.id("gravity").unwrap() as i32);
            data.put_f64(0.04);
            write_varint(&mut data, 0);

            let mut body = Body::default();
            let mut entities = Entities::default();
            update_movement_attributes(
                &mut Cursor::new(&data),
                protocol,
                41,
                &mut entities,
                &mut body,
            )
            .unwrap();
            assert_eq!(body.attributes.speed, 0.1);
            update_movement_attributes(
                &mut Cursor::new(&data),
                protocol,
                42,
                &mut entities,
                &mut body,
            )
            .unwrap();
            body.respawn_attributes(true);
            assert!((body.attributes.speed - 0.27).abs() < 1e-12);
            assert_eq!(body.attributes.gravity, 0.04);
            body.respawn_attributes(false);
            assert_eq!(body.attributes.speed, 0.1);
            assert_eq!(body.attributes.gravity, 0.04);
        }
    }

    #[test]
    fn lp_vec3_decodes() {
        assert_eq!(
            read_lp_vec3(&mut Cursor::new(&[0u8][..])).unwrap(),
            [0.0; 3]
        );

        let x = 16383u64;
        let y = 32766u64;
        let z = 16383u64;
        let packed = 1 | (x << 3) | (y << 18) | (z << 33);
        let mut bytes = vec![packed as u8, (packed >> 8) as u8];
        bytes.extend_from_slice(&((packed >> 16) as u32).to_be_bytes());
        let v = read_lp_vec3(&mut Cursor::new(&bytes[..])).unwrap();
        assert!(
            v[0].abs() < 1e-3 && (v[1] - 1.0).abs() < 1e-9 && v[2].abs() < 1e-3,
            "{v:?}"
        );
    }

    #[test]
    fn offline_uuid_is_v3() {
        let u = offline_uuid("OmarBot0001");
        assert_eq!(u[6] >> 4, 3);
        assert_eq!(u[8] >> 6, 2);
    }
}
