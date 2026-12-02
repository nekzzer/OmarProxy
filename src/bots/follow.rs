use crate::protocol::*;
use bytes::Buf;
use std::{
    io::Cursor,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SPIN_RADIANS_PER_SEC: f64 = std::f64::consts::TAU / 5.0;
const RANDOM_RADIUS: f64 = 8.0;
#[derive(Default)]
pub struct Target {
    pub pos: Option<[f64; 3]>,
    pub dimension: String,
    pub enabled: bool,
    pub seen: Option<Instant>,
}
pub type Shared = Arc<Mutex<Target>>;
pub struct Controller(pub Shared);
impl Default for Controller {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Target::default())))
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        let mut t = self.0.lock().unwrap_or_else(|e| e.into_inner());
        t.enabled = false;
        t.pos = None;
    }
}
impl Controller {
    pub fn command(&self, cmd: &str, server: &str, owner: &str) -> Option<String> {
        let mut a = cmd.split_whitespace();
        if !matches!(a.next()?, "bots" | ".bots" | "/bots") {
            return None;
        }
        let action = a.next()?;
        let rest: Vec<&str> = a.collect();
        match action {
            "figure" => Some(
                self.figure(&rest, server, owner)
                    .unwrap_or_else(|e| format!("§c{e}")),
            ),
            "spin" => Some(
                self.spin(&rest, server, owner)
                    .unwrap_or_else(|e| format!("§c{e}")),
            ),
            "move" | "goto" => Some(
                self.move_to(&rest, server, owner)
                    .unwrap_or_else(|e| format!("§c{e}")),
            ),
            "randommove" | "wander" | "roam" => Some(self.random(server, owner)),
            "follow" => {
                let enabled = rest.first() != Some(&"off");
                self.0.lock().unwrap_or_else(|e| e.into_inner()).enabled = enabled;
                let mut m = super::lock();
                for b in &mut m.bots {
                    if b.server == server && b.owner == owner {
                        *b.follow.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(Goal::Follow(self.0.clone()));
                    }
                }
                Some(
                    if enabled {
                        "§aБоты следуют за тобой. /bots follow off: остановить."
                    } else {
                        "§7Следование выключено."
                    }
                    .into(),
                )
            }
            _ => None,
        }
    }

    fn assign(
        &self,
        server: &str,
        owner: &str,
        mut make: impl FnMut(usize, usize) -> Goal,
    ) -> usize {
        let mut m = super::lock();
        m.prune();
        let targets: Vec<_> = m
            .bots
            .iter()
            .filter(|b| {
                b.owner == owner
                    && b.server == server
                    && *b.status.lock().unwrap_or_else(|e| e.into_inner())
                        == super::BotStatus::Online
            })
            .map(|b| b.follow.clone())
            .collect();
        let total = targets.len();
        for (index, follow) in targets.iter().enumerate() {
            *follow.lock().unwrap_or_else(|e| e.into_inner()) = Some(make(index, total));
        }
        total
    }

    fn leader_dimension(&self, need_position: bool) -> anyhow::Result<String> {
        let t = self.0.lock().unwrap_or_else(|e| e.into_inner());
        anyhow::ensure!(
            !t.dimension.is_empty(),
            "Не получено измерение. Подожди загрузки мира."
        );
        if need_position {
            anyhow::ensure!(t.pos.is_some(), "Сначала немного пройдись по серверу.");
        }
        Ok(t.dimension.clone())
    }

    fn spin(&self, args: &[&str], server: &str, owner: &str) -> anyhow::Result<String> {
        let radius = args
            .first()
            .map(|s| s.parse::<f64>())
            .transpose()
            .map_err(|_| anyhow::anyhow!("Радиус числом, например 3."))?
            .unwrap_or(3.0);
        anyhow::ensure!((0.5..=32.0).contains(&radius), "Радиус от 0.5 до 32.");
        let dimension = self.leader_dimension(true)?;
        self.0.lock().unwrap_or_else(|e| e.into_inner()).enabled = true;
        let leader = self.0.clone();
        let since = Instant::now();
        let n = self.assign(server, owner, |index, total| Goal::Spin {
            leader: leader.clone(),
            radius,
            phase: index as f64 / total.max(1) as f64 * std::f64::consts::TAU,
            since,
            dimension: dimension.clone(),
        });
        anyhow::ensure!(n > 0, "На этом сервере нет твоих ботов онлайн.");
        Ok(format!(
            "§aБоты кружат вокруг тебя: {n}. §7/bots follow off: остановить."
        ))
    }

    fn move_to(&self, args: &[&str], server: &str, owner: &str) -> anyhow::Result<String> {
        anyhow::ensure!(args.len() == 3, "Использование: /bots move <x> <y> <z>");
        let mut coords = [0.0_f64; 3];
        for (slot, value) in coords.iter_mut().zip(args) {
            *slot = value
                .parse()
                .map_err(|_| anyhow::anyhow!("Координаты числом: /bots move <x> <y> <z>"))?;
        }
        anyhow::ensure!(
            coords.iter().all(|v| v.is_finite() && v.abs() < 3.0e7),
            "Координаты вне мира."
        );
        let dimension = self.leader_dimension(false)?;
        self.0.lock().unwrap_or_else(|e| e.into_inner()).enabled = true;
        let leader = self.0.clone();
        let n = self.assign(server, owner, |_, _| Goal::Point {
            leader: leader.clone(),
            position: coords,
            dimension: dimension.clone(),
        });
        anyhow::ensure!(n > 0, "На этом сервере нет твоих ботов онлайн.");
        Ok(format!(
            "§aИдут к {:.0} {:.0} {:.0}: {n}.",
            coords[0], coords[1], coords[2]
        ))
    }

    fn random(&self, server: &str, owner: &str) -> String {
        let dimension = match self.leader_dimension(true) {
            Ok(dimension) => dimension,
            Err(e) => return format!("§c{e}"),
        };
        self.0.lock().unwrap_or_else(|e| e.into_inner()).enabled = true;
        let leader = self.0.clone();
        let n = self.assign(server, owner, |_, _| Goal::Random {
            leader: leader.clone(),
            dimension: dimension.clone(),
            waypoint: None,
            next_change: Instant::now(),
        });
        if n == 0 {
            "§7На этом сервере нет твоих ботов онлайн.".into()
        } else {
            format!("§aБоты бродят рядом: {n}. §7/bots follow off: остановить.")
        }
    }
    fn figure(&self, args: &[&str], server: &str, owner: &str) -> anyhow::Result<String> {
        if args == ["off"] {
            let m = super::lock();
            let mut count = 0;
            for bot in m
                .bots
                .iter()
                .filter(|b| b.owner == owner && b.server == server)
            {
                let mut goal = bot.follow.lock().unwrap_or_else(|e| e.into_inner());
                if matches!(*goal, Some(Goal::Figure { .. })) {
                    *goal = None;
                    count += 1;
                }
            }
            return Ok(format!("§7Построение остановлено: {count}."));
        }
        enum Request {
            Shape(super::formation::Shape, f64),
            Text(String, f64),
        }
        let request = if matches!(args.first().copied(), Some("text" | "текст")) {
            let mut words = &args[1..];
            anyhow::ensure!(!words.is_empty(), "/bots figure text <текст> [интервал]");
            let spacing = if words.len() > 1 {
                match words.last().unwrap().parse::<f64>() {
                    Ok(spacing) => {
                        words = &words[..words.len() - 1];
                        spacing
                    }
                    Err(_) => 1.5,
                }
            } else {
                1.5
            };
            Request::Text(words.join(" "), spacing)
        } else {
            anyhow::ensure!(
                (1..=2).contains(&args.len()),
                "/bots figure circle|line|square|text|off [интервал]"
            );
            let shape = super::formation::Shape::parse(args[0])
                .ok_or_else(|| anyhow::anyhow!("Фигуры: circle, line, square, text."))?;
            let spacing = args
                .get(1)
                .map(|s| s.parse::<f64>())
                .transpose()
                .map_err(|_| anyhow::anyhow!("Укажи интервал числом, например 1.5."))?
                .unwrap_or(1.5);
            Request::Shape(shape, spacing)
        };
        let (center, dimension) = {
            let leader = self.0.lock().unwrap_or_else(|e| e.into_inner());
            anyhow::ensure!(
                !leader.dimension.is_empty(),
                "Не получено измерение. Подожди загрузки мира."
            );
            (
                leader
                    .pos
                    .ok_or_else(|| anyhow::anyhow!("Сначала немного пройдись по серверу."))?,
                leader.dimension.clone(),
            )
        };
        let mut m = super::lock();
        m.prune();
        let bots: Vec<_> = m
            .bots
            .iter()
            .filter(|b| {
                b.owner == owner
                    && b.server == server
                    && *b.status.lock().unwrap_or_else(|e| e.into_inner())
                        == super::BotStatus::Online
            })
            .collect();
        let (points, label) = match request {
            Request::Shape(shape, spacing) => (
                super::formation::points(shape, bots.len(), spacing)?,
                shape.label(),
            ),
            Request::Text(text, spacing) => {
                let points = super::formation::text_points(&text, spacing)?;
                anyhow::ensure!(
                    points.len() <= bots.len(),
                    "Для текста нужно {} ботов, онлайн: {}.",
                    points.len(),
                    bots.len()
                );
                (points, "Текст")
            }
        };
        let assigned = points.len();
        self.0.lock().unwrap_or_else(|e| e.into_inner()).enabled = true;
        for (index, bot) in bots.iter().enumerate() {
            let mut goal = bot.follow.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(offset) = points.get(index) {
                *goal = Some(Goal::Figure {
                    leader: self.0.clone(),
                    position: [center[0] + offset[0], center[1], center[2] + offset[1]],
                    dimension: dimension.clone(),
                });
            } else if matches!(*goal, Some(Goal::Figure { .. })) {
                *goal = None;
            }
        }
        Ok(format!(
            "§a{}: {} ботов. §7/bots figure off: остановить.",
            label, assigned
        ))
    }
    pub fn observe(&self, p: &[u8], clientbound: bool) -> anyhow::Result<()> {
        let mut r = Cursor::new(p);
        let id = read_varint(&mut r)?;
        let mut t = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if clientbound && matches!(id, 0x30 | 0x50) {
            if id == 0x30 {
                anyhow::ensure!(r.remaining() >= 5, "login");
                r.advance(5);
                let n = read_varint(&mut r)?;
                anyhow::ensure!((0..=1024).contains(&n), "dimensions");
                for _ in 0..n {
                    read_string(&mut r, 32767)?;
                }
                for _ in 0..3 {
                    read_varint(&mut r)?;
                }
                anyhow::ensure!(r.remaining() >= 3, "login");
                r.advance(3);
            }
            read_varint(&mut r)?;
            t.dimension = read_string(&mut r, 32767)?;
            t.pos = None;
        } else if !clientbound && matches!(id, 0x1d | 0x1e) && r.remaining() >= 24 {
            let p = [r.get_f64(), r.get_f64(), r.get_f64()];
            if p.iter().all(|v| v.is_finite()) {
                t.pos = Some(p);
                t.seen = Some(Instant::now());
            }
        } else if clientbound && id == 0x46 {
            read_varint(&mut r)?;
            anyhow::ensure!(r.remaining() >= 60, "teleport");
            let mut p = [r.get_f64(), r.get_f64(), r.get_f64()];
            r.advance(32);
            let flags = r.get_i32();
            for (i, v) in p.iter_mut().enumerate() {
                if flags & (1 << i) != 0 {
                    *v += t.pos.unwrap_or([0.; 3])[i];
                }
            }
            if p.iter().all(|v| v.is_finite()) {
                t.pos = Some(p);
                t.seen = Some(Instant::now());
            }
        }
        Ok(())
    }
}
#[derive(Clone)]
pub enum Goal {
    Follow(Shared),
    Figure {
        leader: Shared,
        position: [f64; 3],
        dimension: String,
    },
    Spin {
        leader: Shared,
        radius: f64,
        phase: f64,
        since: Instant,
        dimension: String,
    },
    Point {
        leader: Shared,
        position: [f64; 3],
        dimension: String,
    },
    Random {
        leader: Shared,
        dimension: String,
        waypoint: Option<[f64; 3]>,
        next_change: Instant,
    },
}
pub type Follow = Arc<Mutex<Option<Goal>>>;

#[derive(Debug, PartialEq)]
pub struct Destination {
    pub position: [f64; 3],
    pub tolerance: f64,
    pub range: f64,
}

pub fn destination(f: &Follow, dimension: &str) -> Option<Destination> {
    let mut guard = f.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_mut()? {
        Goal::Follow(shared) => {
            let t = shared.lock().unwrap_or_else(|e| e.into_inner());
            if !t.enabled || t.dimension != dimension || t.seen?.elapsed().as_secs() > 5 {
                return None;
            }
            Some(Destination {
                position: t.pos?,
                tolerance: 2.0,
                range: 64.0,
            })
        }
        Goal::Figure {
            leader,
            position,
            dimension: assigned,
        } => {
            let t = leader.lock().unwrap_or_else(|e| e.into_inner());
            if !t.enabled || t.pos.is_none() || t.dimension != *assigned || assigned != dimension {
                return None;
            }
            Some(Destination {
                position: *position,
                tolerance: 0.3,
                range: 256.0,
            })
        }
        Goal::Point {
            leader,
            position,
            dimension: assigned,
        } => {
            let t = leader.lock().unwrap_or_else(|e| e.into_inner());
            if !t.enabled || t.dimension != *assigned || assigned != dimension {
                return None;
            }
            Some(Destination {
                position: *position,
                tolerance: 0.4,
                range: 1024.0,
            })
        }
        Goal::Spin {
            leader,
            radius,
            phase,
            since,
            dimension: assigned,
        } => {
            let t = leader.lock().unwrap_or_else(|e| e.into_inner());
            if !t.enabled || t.dimension != *assigned || assigned != dimension {
                return None;
            }
            let center = t.pos?;
            let angle = since.elapsed().as_secs_f64() * SPIN_RADIANS_PER_SEC + *phase;
            Some(Destination {
                position: [
                    center[0] + *radius * angle.cos(),
                    center[1],
                    center[2] + *radius * angle.sin(),
                ],
                tolerance: 0.25,
                range: 256.0,
            })
        }
        Goal::Random {
            leader,
            dimension: assigned,
            waypoint,
            next_change,
        } => {
            let center = {
                let t = leader.lock().unwrap_or_else(|e| e.into_inner());
                if !t.enabled || t.dimension != *assigned || assigned != dimension {
                    return None;
                }
                t.pos?
            };
            if waypoint.is_none() || Instant::now() >= *next_change {
                let r = uuid::Uuid::new_v4().as_u128();
                let axis = |shift: u32| ((r >> shift & 0xffff) as f64 / 65535.0 - 0.5) * 2.0;
                *waypoint = Some([
                    center[0] + axis(0) * RANDOM_RADIUS,
                    center[1],
                    center[2] + axis(16) * RANDOM_RADIUS,
                ]);
                *next_change =
                    Instant::now() + Duration::from_millis(1500 + (r >> 32 & 0x7ff) as u64);
            }
            Some(Destination {
                position: (*waypoint)?,
                tolerance: 1.0,
                range: 256.0,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BufMut;
    #[tokio::test]
    async fn figure_is_scoped_fixed_and_stops_on_dimension_change_or_disconnect() {
        let controller = Controller::default();
        controller.observe(&crate::world::login(), true).unwrap();
        let mut movement = packet(0x1d);
        for v in [10.0, 65.0, 20.0] {
            movement.put_f64(v);
        }
        movement.put_u8(1);
        controller.observe(&movement, false).unwrap();
        let target = "127.0.0.1:24445";
        {
            let mut m = super::super::lock();
            for (i, (owner, server)) in [
                ("figure_a", target),
                ("figure_a", target),
                ("figure_a", target),
                ("figure_b", target),
                ("figure_a", "127.0.0.1:24446"),
            ]
            .into_iter()
            .enumerate()
            {
                m.bots.push(super::super::Bot {
                    owner: owner.into(),
                    server: server.into(),
                    name: format!("figure_{i}"),
                    status: Arc::new(Mutex::new(super::super::BotStatus::Online)),
                    follow: Default::default(),
                    chat: tokio::sync::mpsc::channel(1).0,
                    actions: tokio::sync::mpsc::channel(1).0,
                    task: tokio::spawn(std::future::pending()),
                });
            }
        }
        assert!(controller
            .command("bots figure text A", target, "figure_a")
            .unwrap()
            .contains("нужно 18 ботов"));
        assert!(controller
            .command("bots figure text .", target, "figure_a")
            .unwrap()
            .contains("Текст: 1 ботов"));
        assert!(controller
            .command("bots figure circle 1.5", target, "figure_a")
            .unwrap()
            .contains("3 ботов"));
        let goals: Vec<_> = {
            let m = super::super::lock();
            for b in m.bots.iter().filter(|b| {
                (b.owner == "figure_b") || (b.owner == "figure_a" && b.server != target)
            }) {
                assert!(b.follow.lock().unwrap().is_none());
            }
            m.bots
                .iter()
                .filter(|b| b.owner == "figure_a" && b.server == target)
                .map(|b| b.follow.clone())
                .collect()
        };
        let before = destination(&goals[0], "minecraft:overworld").unwrap();
        assert_eq!(before.position[1], 65.0);
        assert_eq!(before.tolerance, 0.3);
        {
            controller.0.lock().unwrap().pos = Some([30.0, 65.0, 40.0]);
        }
        assert_eq!(destination(&goals[0], "minecraft:overworld"), Some(before));
        {
            controller.0.lock().unwrap().dimension = "minecraft:the_nether".into();
        }
        assert!(destination(&goals[0], "minecraft:overworld").is_none());
        {
            controller.0.lock().unwrap().dimension = "minecraft:overworld".into();
        }
        assert!(controller
            .command("bots figure off", target, "figure_a")
            .unwrap()
            .contains("3"));
        assert!(goals.iter().all(|goal| goal.lock().unwrap().is_none()));
        controller.command("bots figure square 1.5", target, "figure_a");
        drop(controller);
        assert!(goals
            .iter()
            .all(|goal| destination(goal, "minecraft:overworld").is_none()));
        super::super::stop("figure_a");
        super::super::stop("figure_b");
    }
    #[test]
    fn position_and_disconnect() {
        let controller = Controller::default();
        let shared = controller.0.clone();
        let follower = Arc::new(Mutex::new(Some(Goal::Follow(shared.clone()))));
        {
            let mut t = shared.lock().unwrap();
            t.enabled = true;
            t.dimension = "minecraft:overworld".into();
        }
        let mut p = packet(0x1d);
        for v in [1.0, 64.0, 2.0] {
            p.put_f64(v);
        }
        p.put_u8(1);
        controller.observe(&p, false).unwrap();
        assert_eq!(
            destination(&follower, "minecraft:overworld").map(|d| d.position),
            Some([1.0, 64.0, 2.0])
        );
        assert!(destination(&follower, "minecraft:the_nether").is_none());
        drop(controller);
        assert!(destination(&follower, "minecraft:overworld").is_none());
    }
}
