use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const AIR: u8 = 0;
pub const START: u8 = 5;
pub const STEP_A: u8 = 6;
pub const STEP_B: u8 = 7;
pub const CHECKPOINT: u8 = 4;
pub const FINISH: u8 = 8;

const CENTER: (i32, i32) = (8, 8);
const RADII: [i32; 2] = [18, 13];
const CHECKPOINT_EVERY: usize = 12;

pub struct Course {
    pub path: Vec<([i32; 3], u8)>,
    pub blocks: HashMap<(i32, i32, i32), u8>,
    pub checkpoints: Vec<[i32; 3]>,
    pub start: [i32; 3],
    pub finish: [i32; 3],
}

fn ring(t: i32, r: i32) -> ((i32, i32), (i32, i32)) {
    let (cx, cz) = CENTER;
    let t = t.rem_euclid(8 * r);
    let (side, off) = (t / (2 * r), t % (2 * r));
    match side {
        0 => ((cx - r + off, cz - r), (0, -1)),
        1 => ((cx + r, cz - r + off), (1, 0)),
        2 => ((cx + r - off, cz + r), (0, 1)),
        _ => ((cx - r, cz + r - off), (-1, 0)),
    }
}

fn build() -> Course {
    let mut seed: u32 = 0x5eed_1337;
    let mut rand = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % n
    };
    let mut path: Vec<[i32; 3]> = Vec::new();
    let mut y = 65;
    let start_t = 4 * RADII[0];
    let (s, _) = ring(start_t, RADII[0]);
    path.push([s.0, y, s.1]);
    let mut lateral = 0;
    for (lap, &r) in RADII.iter().enumerate() {
        let first_t = 4 * r;
        if lap > 0 {
            let (target, _) = ring(first_t, r);
            let mut last = *path.last().unwrap();
            loop {
                let (dx, dz) = (target.0 - last[0], target.1 - last[2]);
                if dx * dx + dz * dz <= 9 {
                    break;
                }
                let len = ((dx * dx + dz * dz) as f64).sqrt();
                let k = 3.0 / len;
                last = [
                    last[0] + (dx as f64 * k).round() as i32,
                    last[1],
                    last[2] + (dz as f64 * k).round() as i32,
                ];
                path.push(last);
            }
            let d = (target.0 - last[0]).pow(2) + (target.1 - last[2]).pow(2);
            if d >= 4 {
                y = last[1] + 1;
                path.push([target.0, y, target.1]);
            } else {
                y = last[1];
            }
            lateral = 0;
        }
        let mut t = first_t;
        while t < first_t + 8 * r - 4 {
            let up = rand(2) == 0 && y < 120;
            let forward = if up { 2 + rand(2) as i32 } else { 3 + rand(2) as i32 };
            t += forward;
            if up {
                y += 1;
            } else {
                lateral = (lateral + rand(3) as i32 - 1).clamp(-1, 1);
            }
            let prev = *path.last().unwrap();
            let mut up = up;
            let next = loop {
                let ((x, z), (nx, nz)) = ring(t, r);
                let options = [[x + nx * lateral, z + nz * lateral], [x, z]];
                let d = |p: [i32; 2]| (p[0] - prev[0]).pow(2) + (p[1] - prev[2]).pow(2);
                let max = if up { 9 } else { 16 };
                if let Some(p) = options.iter().find(|p| (4..=max).contains(&d(**p))) {
                    break [p[0], y, p[1]];
                }
                lateral = 0;
                if d(options[1]) < 4 {
                    t += 1;
                } else if up {
                    up = false;
                    y -= 1;
                } else {
                    t -= 1;
                }
            };
            path.push(next);
        }
    }
    let mut blocks = HashMap::new();
    let mut tagged = Vec::new();
    let mut checkpoints = Vec::new();
    let last = path.len() - 1;
    for (i, &p) in path.iter().enumerate() {
        let kind = if i == 0 {
            START
        } else if i == last {
            FINISH
        } else if i % CHECKPOINT_EVERY == 0 {
            checkpoints.push(p);
            CHECKPOINT
        } else if i % 2 == 0 {
            STEP_A
        } else {
            STEP_B
        };
        tagged.push((p, kind));
        blocks.insert((p[0], p[1], p[2]), kind);
    }
    let finish = path[last];
    for dx in -1..=1 {
        for dz in -1..=1 {
            blocks.insert((finish[0] + dx, finish[1], finish[2] + dz), FINISH);
        }
    }
    Course {
        path: tagged,
        blocks,
        checkpoints,
        start: path[0],
        finish,
    }
}

pub fn course() -> &'static Course {
    static C: OnceLock<Course> = OnceLock::new();
    C.get_or_init(build)
}

pub fn block(x: i32, y: i32, z: i32) -> u8 {
    course().blocks.get(&(x, y, z)).copied().unwrap_or(AIR)
}

fn standing_on(at: [f64; 3]) -> Option<(i32, i32, i32, u8)> {
    let by = at[1].round() as i32 - 1;
    if (at[1] - (by + 1) as f64).abs() > 0.01 {
        return None;
    }
    for dx in [0.0, -0.3, 0.3] {
        for dz in [0.0, -0.3, 0.3] {
            let (x, z) = ((at[0] + dx).floor() as i32, (at[2] + dz).floor() as i32);
            let kind = block(x, by, z);
            if kind != AIR {
                return Some((x, by, z, kind));
            }
        }
    }
    None
}

pub enum Event {
    Started,
    Checkpoint(usize),
    Finished(Duration),
    Respawn([f64; 3]),
}

#[derive(Default)]
pub struct Run {
    started: Option<Instant>,
    on_start: bool,
    checkpoint: Option<usize>,
}

impl Run {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, at: [f64; 3]) -> Option<Event> {
        let c = course();
        match standing_on(at) {
            Some((x, y, z, START)) if [x, y, z] == c.start => {
                self.on_start = true;
                self.started = Some(Instant::now());
                self.checkpoint = None;
                return None;
            }
            Some((_, _, _, FINISH)) if self.started.is_some() => {
                let time = self.started.take()?.elapsed();
                self.checkpoint = None;
                return Some(Event::Finished(time));
            }
            Some((x, y, z, CHECKPOINT)) if self.started.is_some() => {
                let n = c.checkpoints.iter().position(|p| *p == [x, y, z])?;
                if self.checkpoint.map_or(true, |old| n > old) {
                    self.checkpoint = Some(n);
                    return Some(Event::Checkpoint(n + 1));
                }
                return None;
            }
            _ => {}
        }
        if self.on_start && self.started.is_some() && standing_on(at).is_none() {
            self.on_start = false;
            self.started = Some(Instant::now());
            return Some(Event::Started);
        }
        let cp = c.checkpoints.get(self.checkpoint?)?;
        if self.started.is_some() && at[1] < (cp[1] + 1) as f64 - 4.0 {
            return Some(Event::Respawn([cp[0] as f64 + 0.5, (cp[1] + 1) as f64, cp[2] as f64 + 0.5]));
        }
        None
    }
}

pub fn format_time(d: Duration) -> String {
    let ms = d.as_millis();
    format!("{}:{:02}.{}", ms / 60_000, ms / 1000 % 60, ms / 100 % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_is_long_and_jumpable() {
        let c = course();
        assert!(c.path.len() >= 70, "{}", c.path.len());
        for w in c.path.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            let dy = b[1] - a[1];
            let dist = (((b[0] - a[0]).pow(2) + (b[2] - a[2]).pow(2)) as f64).sqrt();
            assert!((0..=1).contains(&dy), "{a:?} {b:?}");
            assert!(dist >= 2.0 && dist <= if dy == 1 { 3.2 } else { 4.2 }, "{a:?} {b:?}");
        }
        for &(x, y, z) in c.blocks.keys() {
            assert!((-32..48).contains(&x) && (-32..48).contains(&z) && (65..128).contains(&y), "{x} {y} {z} len {}", c.path.len());
        }
    }
}
