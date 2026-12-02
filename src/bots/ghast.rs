use super::{control, follow, settings, BotStatus};
use anyhow::{anyhow, Context, Result};
use ghast::{
    auth::{
        connect::{Connector, ProxyPolicy, TargetAddr, Timeouts},
        socks5::Socks5Proxy,
    },
    inventory::{Click, ClickError, DragKind, DragStage},
    world::SharedChunks,
    Account, Behavior, ClickRefused, Client, Controls, GameVersion, TickContext,
};
use std::{
    io::Cursor,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Backend {
    version: GameVersion,
    chunks: SharedChunks,
}

impl Backend {
    pub fn for_protocol(protocol: i32) -> Option<Self> {
        let version = version(protocol)?;
        version.enabled().then(|| Self {
            version,
            chunks: SharedChunks::new(),
        })
    }
}

fn version(protocol: i32) -> Option<GameVersion> {
    protocol.to_string().parse().ok()
}

pub async fn run(
    name: String,
    host: String,
    port: u16,
    backend: Backend,
    status: Arc<Mutex<BotStatus>>,
    control: &mut control::ClientControl,
    settings: settings::Settings,
    route: &mut Option<super::proxy::Endpoint>,
) -> Result<()> {
    let version = backend.version;
    let server = format!("{host}:{port}");
    tracing::info!(
        bot = %name,
        server = %server,
        protocol = version.protocol(),
        proxy = settings.use_proxy,
        "бот: подключаюсь через Ghast"
    );

    if settings.use_proxy && route.is_none() {
        *route = Some(super::proxy::pick_socks5().await?);
    }
    let endpoint = *route;
    let proxy = match endpoint {
        Some(endpoint) => Some(
            format!("socks5h://{}", endpoint.address)
                .parse::<Socks5Proxy>()
                .map_err(|e| anyhow!("некорректный SOCKS5 endpoint: {e}"))?,
        ),
        None => None,
    };
    let connector = Connector::new()
        .with_optional_proxy(proxy)
        .with_policy(if settings.use_proxy {
            ProxyPolicy::RequireProxy
        } else {
            ProxyPolicy::PreferProxy
        })
        .with_timeouts(Timeouts {
            resolve: Duration::from_secs(3),
            connect: Duration::from_secs(3),
            handshake: Duration::from_secs(5),
        });
    let address = TargetAddr::new(&host, port).map_err(|e| anyhow!("{e}"))?;
    let account = Account::offline(&name).map_err(|e| anyhow!("{e}"))?;
    let client = Client::new(address, version, account)
        .connector(connector)
        .shared_chunks(&backend.chunks)
        .login_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(30));

    *status.lock().unwrap_or_else(|e| e.into_inner()) = BotStatus::Configuring;
    let mut behavior = OmarBehavior {
        name: name.clone(),
        version,
        status,
        control,
        settings,
        pending_chat: None,
        registered: false,
        logged_in: false,
        dialogs: Default::default(),
        pending_click: None,
        drop_queue: Default::default(),
        release_right: false,
        offhand_use: None,
        stuck: 0,
        walking: false,
        online: false,
    };
    let result = client.run(&mut behavior).await;
    if let Some(endpoint) = endpoint {
        super::proxy::report(endpoint, behavior.online);
    }
    match result {
        Ok(ghast::SessionEnd::Kicked { reason, json }) => {
            let component = serde_json::from_str::<serde_json::Value>(&json).ok();
            if super::is_shutdown_reason(&reason)
                || component
                    .as_ref()
                    .and_then(|v| v.get("translate"))
                    .and_then(|v| v.as_str())
                    .is_some_and(super::is_shutdown_reason)
            {
                return Err(super::ServerShutdown.into());
            }
            anyhow::bail!("кик в игровой фазе: {reason}");
        }
        Err(ghast::ClientError::LoginRefused(reason)) => {
            anyhow::bail!("вход отклонён: {}", crate::protocol::login_reason(&reason));
        }
        Ok(ghast::SessionEnd::ServerClosed) => anyhow::bail!("Сервер закрыл соединение"),
        Ok(end) => {
            tracing::info!(bot = %name, server = %server, ?end, "бот: Ghast-сессия завершена");
            Ok(())
        }
        Err(e) => Err(anyhow!(e)).with_context(|| format!("Ghast {} ({server})", version.name())),
    }
}

struct PendingClick {
    click: Click,
    retries: u8,
}

struct OffhandUse {
    expected: Option<ghast::inventory::Stack>,
    phase: OffhandPhase,
    wait: u8,
}

enum OffhandPhase {
    WaitForSwap,
    Release,
    Restore,
}

struct OmarBehavior<'a> {
    name: String,
    version: GameVersion,
    status: Arc<Mutex<BotStatus>>,
    control: &'a mut control::ClientControl,
    settings: settings::Settings,
    pending_chat: Option<control::ChatJob>,
    registered: bool,
    logged_in: bool,
    dialogs: super::dialog::Tracker,
    pending_click: Option<PendingClick>,
    drop_queue: std::collections::VecDeque<i16>,
    release_right: bool,
    offhand_use: Option<OffhandUse>,
    stuck: u8,
    walking: bool,
    online: bool,
}

impl OmarBehavior<'_> {
    fn set_status(&self, status: BotStatus) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    }

    fn answer_dialogs(&mut self, ctx: &mut TickContext<'_>) -> bool {
        let Some((show, click)) = super::dialog::ghast_play_ids(self.version.protocol()) else {
            return false;
        };
        let dialogs: Vec<_> = ctx
            .events()
            .raw
            .iter()
            .filter(|p| p.id == show)
            .filter_map(|p| super::dialog::parse_show_dialog(&p.body, true))
            .collect();
        let mut sent = false;
        for dialog in dialogs {
            match self.dialogs.handle(&dialog, &self.settings.password, &self.name) {
                Some(super::dialog::Reply::Custom { id, payload }) => {
                    ctx.send_raw(click, super::dialog::custom_click_body(&id, payload.as_ref()).freeze());
                }
                Some(super::dialog::Reply::Command(command)) => ctx.chat(format!("/{command}")),
                None => continue,
            }
            sent = true;
        }
        sent
    }

    fn auto_auth(&mut self, ctx: &mut TickContext<'_>) -> bool {
        if !self.settings.auto_register {
            return false;
        }
        let dialog = self.answer_dialogs(ctx);
        let mut command = None;
        for message in &ctx.events().chat {
            let text = message.text().to_lowercase();
            if text.contains("/register") && !self.registered {
                self.registered = true;
                command = Some(format!(
                    "/register {} {}",
                    self.settings.password, self.settings.password
                ));
            } else if text.contains("/login") && !self.logged_in {
                self.logged_in = true;
                command = Some(format!("/login {}", self.settings.password));
            }
        }
        if let Some(command) = command {
            ctx.chat(command);
            true
        } else {
            dialog
        }
    }

    fn service_chat(&mut self, ctx: &mut TickContext<'_>) {
        if self.pending_chat.is_none() {
            self.pending_chat = self.control.chat.try_recv().ok();
        }
        let now = Instant::now();
        if self
            .pending_chat
            .as_ref()
            .is_some_and(|job| job.send_at <= now)
        {
            if let Some(job) = self.pending_chat.take() {
                if job.expires_at > now {
                    ctx.chat(job.text.to_string());
                }
            }
        }
    }

    fn service_click(&mut self, ctx: &mut TickContext<'_>) {
        let Some(mut pending) = self.pending_click.take() else {
            return;
        };
        if ctx.open_window().is_none() && !ctx.inventory().inventory_open() {
            if let Err(e) = ctx.open_inventory() {
                tracing::debug!(bot = %self.name, "Ghast inventory open refused: {e}");
            }
            pending.retries = pending.retries.saturating_sub(1);
            self.pending_click = (pending.retries > 0).then_some(pending);
            return;
        }
        match ctx.click(pending.click) {
            Ok(_) => {}
            Err(ClickRefused::Turning)
            | Err(ClickRefused::Inventory(
                ClickError::Pending | ClickError::Resyncing | ClickError::SameTick,
            )) => {
                pending.retries = pending.retries.saturating_sub(1);
                if pending.retries > 0 {
                    self.pending_click = Some(pending);
                } else {
                    tracing::debug!(bot = %self.name, "Ghast inventory click timed out locally");
                }
            }
            Err(e) => {
                tracing::debug!(bot = %self.name, "Ghast inventory click refused: {e}");
            }
        }
    }

    fn service_hands(&mut self, ctx: &mut TickContext<'_>) {
        if self.release_right {
            let mut buttons = ctx.buttons();
            buttons.right = false;
            ctx.set_buttons(buttons);
            self.release_right = false;
        }
        let Some(mut pending) = self.offhand_use.take() else {
            return;
        };
        match pending.phase {
            OffhandPhase::WaitForSwap => {
                if ctx.inventory().held() == pending.expected.as_ref() {
                    let mut buttons = ctx.buttons();
                    buttons.right = true;
                    ctx.set_buttons(buttons);
                    self.release_right = true;
                    pending.phase = OffhandPhase::Release;
                } else if pending.wait > 1 {
                    pending.wait -= 1;
                } else {
                    tracing::debug!(bot = %self.name, "Ghast offhand swap was not confirmed");
                    return;
                }
            }
            OffhandPhase::Release => pending.phase = OffhandPhase::Restore,
            OffhandPhase::Restore => {
                ctx.swap_hands();
                return;
            }
        }
        self.offhand_use = Some(pending);
    }

    fn perform_action(&mut self, ctx: &mut TickContext<'_>, action: control::Action) {
        use control::{Action, Hand};
        match action {
            Action::SelectSlot(slot) => ctx.select_slot(slot),
            Action::SwapOffhand => {
                if !ctx.swap_hands() {
                    tracing::debug!(bot = %self.name, "Ghast offhand swap refused");
                }
            }
            Action::UseItem(Hand::Main) => {
                let mut buttons = ctx.buttons();
                buttons.right = true;
                ctx.set_buttons(buttons);
                self.release_right = true;
            }
            Action::UseItem(Hand::Off) => {
                if self.version == GameVersion::V1_8_9 {
                    tracing::debug!(bot = %self.name, "1.8 has no offhand");
                } else {
                    let expected = ctx.inventory().offhand().cloned();
                    if ctx.swap_hands() {
                        self.offhand_use = Some(OffhandUse {
                            expected,
                            phase: OffhandPhase::WaitForSwap,
                            wait: 100,
                        });
                    }
                }
            }
            Action::Swing(Hand::Main) => ctx.swing(),
            Action::Swing(Hand::Off) => {
                if !swing_offhand(ctx, self.version) {
                    tracing::debug!(bot = %self.name, "1.8 has no offhand");
                }
            }
            Action::InventoryClick { slot, button, mode } => {
                if let Some(click) = wire_click(slot, button, mode) {
                    self.pending_click = Some(PendingClick {
                        click,
                        retries: 100,
                    });
                }
            }
            Action::MirrorClick(payload) => {
                if let Some(click) = mirrored_click(&payload) {
                    self.pending_click = Some(PendingClick {
                        click,
                        retries: 100,
                    });
                } else {
                    tracing::debug!(bot = %self.name, "unsupported mirrored inventory click");
                }
            }
            Action::Attack(entity) => {
                if !ctx.attack(entity) {
                    tracing::debug!(bot = %self.name, "Ghast attack refused");
                }
            }
            Action::Interact(_entity) => {
                tracing::debug!(bot = %self.name, "interact по id доступен только на 1.21.11+");
            }
            Action::Drop(all) => {
                if !ctx.drop_held(all) {
                    tracing::debug!(bot = %self.name, "Ghast drop refused");
                }
            }
            Action::DropAll => {
                self.drop_queue = (5..=45).collect();
            }
            Action::CloseWindow => {
                let _ = ctx.close_window();
            }
        }
    }

    fn apply_follow(&mut self, ctx: &mut TickContext<'_>) {
        if ctx.events().died {
            ctx.respawn();
        }
        let pose = *ctx.pose();
        let dimension = canonical_dimension(ctx.dimension());
        let target = follow::destination(&self.control.follow, dimension);
        let mut controls = Controls::NONE;
        if let Some(target) = target {
            let dx = target.position[0] - pose.pos.x;
            let dy = target.position[1] - pose.pos.y;
            let dz = target.position[2] - pose.pos.z;
            let distance = dx.hypot(dz);
            if distance > 0.001 && distance < target.range {
                let yaw = (-dx).atan2(dz).to_degrees() as f32;
                let pitch = ((-dy).atan2(distance).to_degrees() as f32).clamp(-90.0, 90.0);
                if self.pending_click.is_none() {
                    ctx.set_aim(yaw, pitch);
                }
            }
            let walking = distance > target.tolerance && distance < target.range;
            controls.forward = walking;
            controls.sprint = walking && target.tolerance >= 1.0 && distance > 3.0;
            if walking
                && self.walking
                && pose.on_ground
                && pose.motion.x.hypot(pose.motion.z) < 0.003
            {
                self.stuck = self.stuck.saturating_add(1);
            } else {
                self.stuck = 0;
            }
            if pose.flying && distance < target.range {
                controls.jump = dy > 0.1;
                controls.sneak = dy < -0.1;
            } else {
                controls.jump = walking && pose.on_ground && (dy > 0.6 || self.stuck >= 2);
            }
            self.walking = walking;
        } else {
            self.stuck = 0;
            self.walking = false;
        }
        ctx.set_controls(controls);
    }
}

impl Behavior for OmarBehavior<'_> {
    fn name(&self) -> &str {
        &self.name
    }

    fn interests(&self) -> ghast::Interests {
        ghast::Interests::CHAT | ghast::Interests::RECIPES
    }

    fn raw_packets(&self, version: GameVersion) -> std::borrow::Cow<'static, [i32]> {
        match super::dialog::ghast_play_ids(version.protocol()) {
            Some((140, _)) => std::borrow::Cow::Borrowed(&[140]),
            _ => std::borrow::Cow::Borrowed(&[]),
        }
    }

    fn start(&mut self, _ctx: &mut TickContext<'_>) {
        self.online = true;
        self.control.spawn(&self.name);
        self.set_status(BotStatus::Online);
        tracing::info!(bot = %self.name, version = %self.version, "бот подключился к серверу через Ghast");
    }

    fn tick(&mut self, ctx: &mut TickContext<'_>) {
        for message in &ctx.events().chat {
            if !matches!(message.position, ghast::common::ChatPosition::ActionBar) {
                let text = if message.json.is_empty() {
                    super::chat_feed::Text::Legacy(message.text())
                } else {
                    super::chat_feed::Text::Component(crate::translation::v1_16_5::text::json(
                        &String::from_utf8_lossy(message.json.as_ref()),
                    ))
                };
                super::bot_chat(&self.control.owner, &self.name, text);
            }
        }
        self.service_hands(ctx);
        let authenticated = self.auto_auth(ctx);
        if !authenticated {
            self.service_chat(ctx);
        }
        self.service_click(ctx);
        if self.pending_click.is_none() {
            if let Some(slot) = self.drop_queue.pop_front() {
                if let Some(click) = wire_click(slot, 1, 4) {
                    self.pending_click = Some(PendingClick { click, retries: 100 });
                }
            }
        }
        if self.pending_click.is_none() && self.drop_queue.is_empty() && self.offhand_use.is_none() {
            if let Ok(action) = self.control.actions.try_recv() {
                self.perform_action(ctx, action);
            }
        }
        self.apply_follow(ctx);
    }
}

fn swing_offhand(ctx: &mut TickContext<'_>, version: GameVersion) -> bool {
    use ghast::protocol;
    let id = match version {
        GameVersion::V1_8_9 => return false,
        GameVersion::V1_12_1 => protocol::v1_12_1::play::serverbound::id::ARM_ANIMATION,
        GameVersion::V1_12_2 => protocol::v1_12_2::play::serverbound::id::ARM_ANIMATION,
        GameVersion::V1_16_2 | GameVersion::V1_16_3 | GameVersion::V1_16_5 => {
            protocol::v1_16_5::play::serverbound::id::ARM_ANIMATION
        }
        GameVersion::V26_1 => protocol::v26_1::play::serverbound::id::ARM_ANIMATION,
        GameVersion::V26_2 => protocol::v26_2::play::serverbound::id::ARM_ANIMATION,
        _ => return false,
    };
    ctx.send_raw(id, bytes::Bytes::from_static(&[1]));
    true
}

fn canonical_dimension(dimension: &str) -> &str {
    match dimension {
        "0" => "minecraft:overworld",
        "-1" => "minecraft:the_nether",
        "1" => "minecraft:the_end",
        other => other,
    }
}

fn wire_click(slot: i16, button: u8, mode: u8) -> Option<Click> {
    match mode {
        0 if button <= 1 => Some(Click::Pickup {
            slot,
            right: button == 1,
        }),
        1 if button <= 1 => Some(Click::QuickMove {
            slot,
            right: button == 1,
        }),
        2 => Some(Click::Swap {
            slot,
            hotbar: button,
        }),
        3 => Some(Click::Clone { slot }),
        4 if button <= 1 => Some(Click::Drop {
            slot,
            all: button == 1,
        }),
        5 => {
            let stage = match button & 3 {
                0 => DragStage::Start,
                1 => DragStage::Slot,
                2 => DragStage::End,
                _ => return None,
            };
            let kind = match button >> 2 {
                0 => DragKind::Split,
                1 => DragKind::One,
                2 => DragKind::Clone,
                _ => return None,
            };
            Some(Click::QuickCraft { slot, stage, kind })
        }
        6 if button == 0 => Some(Click::PickupAll { slot }),
        _ => None,
    }
}

fn mirrored_click(payload: &[u8]) -> Option<Click> {
    let mut c = Cursor::new(payload);
    let _container = crate::protocol::read_varint(&mut c).ok()?;
    let _state = crate::protocol::read_varint(&mut c).ok()?;
    let slot = i16::try_from(crate::protocol::read_varint(&mut c).ok()?).ok()?;
    let button = u8::try_from(crate::protocol::read_varint(&mut c).ok()?).ok()?;
    let mode = u8::try_from(crate::protocol::read_varint(&mut c).ok()?).ok()?;
    wire_click(slot, button, mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BytesMut;
    use ghast::inventory::Click;

    #[test]
    fn protocol_coverage_is_explicit() {
        for (protocol, name) in [
            (47, "1.8.9"),
            (338, "1.12.1"),
            (340, "1.12.2"),
            (751, "1.16.2"),
            (753, "1.16.3"),
            (754, "1.16.5"),
            (775, "26.1"),
            (776, "26.2"),
        ] {
            assert_eq!(version(protocol).unwrap().name(), name);
            assert!(Backend::for_protocol(protocol).is_some());
        }
        for protocol in [5, 107, 340 - 1, 763, 767, 774, 777] {
            assert!(
                version(protocol).is_none(),
                "unexpected protocol {protocol}"
            );
        }
    }

    #[test]
    fn legacy_dimensions_match_owner_dimension_names() {
        assert_eq!(canonical_dimension("0"), "minecraft:overworld");
        assert_eq!(canonical_dimension("-1"), "minecraft:the_nether");
        assert_eq!(canonical_dimension("1"), "minecraft:the_end");
        assert_eq!(canonical_dimension("custom:world"), "custom:world");
    }

    #[test]
    fn mirrored_modern_click_becomes_version_agnostic_action() {
        let mut payload = BytesMut::new();
        for value in [3, 41, 27, 1, 2, 0, 0] {
            crate::protocol::write_varint(&mut payload, value);
        }
        assert_eq!(
            mirrored_click(&payload),
            Some(Click::Swap {
                slot: 27,
                hotbar: 1
            })
        );
        assert_eq!(wire_click(10, 1, 0).unwrap().wire(), (10, 1, 0));
        assert_eq!(wire_click(-999, 8, 5).unwrap().wire(), (-999, 8, 5));
        assert!(wire_click(10, 2, 0).is_none());
        assert!(mirrored_click(&[0x80]).is_none());
    }
}
