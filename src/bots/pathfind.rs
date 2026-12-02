
use super::world::{Collision, Inside, World, FLUID_LAVA, FLUID_WATER};
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap},
};

const SAFE_DROP: i32 = 3;
const WATER_DROP: i32 = 16;

#[derive(Clone, Copy, Default)]
struct Cell {
    loaded: bool,
    top: Option<f64>,
    fluid: u8,
    climbable: bool,
    slowing: bool,
}

struct Grid<'a> {
    world: &'a World,
    col: &'a Collision,
    cells: HashMap<[i32; 3], Cell>,
}

impl Grid<'_> {
    fn cell(&mut self, p: [i32; 3]) -> Cell {
        if let Some(c) = self.cells.get(&p) {
            return *c;
        }
        let c = match self.world.block_state(p) {
            None => Cell::default(),
            Some(state) => {
                let m = self.col.motion(state);
                let top = self
                    .col
                    .boxes(state)
                    .iter()
                    .map(|b| b[4])
                    .fold(None, |a: Option<f64>, t| Some(a.map_or(t, |a| a.max(t))));
                Cell {
                    loaded: true,
                    top,
                    fluid: m.fluid,
                    climbable: m.climbable,
                    slowing: m.inside != Inside::None && m.inside != Inside::Honey,
                }
            }
        };
        self.cells.insert(p, c);
        c
    }

    fn feet_ok(&mut self, p: [i32; 3]) -> bool {
        let c = self.cell(p);
        let below = self.cell(down(p));
        c.loaded
            && c.fluid != FLUID_LAVA
            && (c.climbable || c.top.is_none_or(|t| t <= 0.6))
            && below.top.is_none_or(|t| t <= 1.0)
    }

    fn head_ok(&mut self, p: [i32; 3]) -> bool {
        let c = self.cell(p);
        c.loaded && c.fluid != FLUID_LAVA && (c.top.is_none() || c.climbable)
    }

    fn supported(&mut self, p: [i32; 3]) -> bool {
        let c = self.cell(p);
        if c.top.is_some() || c.fluid == FLUID_WATER || c.climbable {
            return true;
        }
        let below = self.cell(down(p));
        below.top.is_some_and(|t| t >= 0.5)
    }

    fn standable(&mut self, p: [i32; 3]) -> bool {
        self.feet_ok(p) && self.head_ok(up(p)) && self.supported(p)
    }

    fn extra_cost(&mut self, p: [i32; 3]) -> f64 {
        let c = self.cell(p);
        let mut cost = 0.0;
        if c.fluid == FLUID_WATER {
            cost += 1.5;
        }
        if c.slowing || self.cell(up(p)).slowing {
            cost += 6.0;
        }
        cost
    }
}

fn up([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y + 1, z]
}

fn down([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y - 1, z]
}

fn add([x, y, z]: [i32; 3], [dx, dy, dz]: [i32; 3]) -> [i32; 3] {
    [x + dx, y + dy, z + dz]
}

#[derive(PartialEq)]
struct Open {
    f: f64,
    g: f64,
    node: [i32; 3],
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.total_cmp(&self.f).then(self.g.total_cmp(&other.g))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub struct Path {
    pub nodes: Vec<[i32; 3]>,
    pub complete: bool,
}

fn neighbors(grid: &mut Grid<'_>, n: [i32; 3], out: &mut Vec<([i32; 3], f64)>) {
    out.clear();
    let here = grid.cell(n);
    let in_water = here.fluid == FLUID_WATER;
    for (dx, dz) in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        let diagonal = dx != 0 && dz != 0;
        if diagonal {
            let open = |grid: &mut Grid<'_>, p: [i32; 3]| grid.feet_ok(p) && grid.head_ok(up(p));
            if !open(grid, add(n, [dx, 0, 0])) || !open(grid, add(n, [0, 0, dz])) {
                continue;
            }
        }
        let base = if diagonal { std::f64::consts::SQRT_2 } else { 1.0 };
        let m = add(n, [dx, 0, dz]);
        if grid.standable(m) {
            out.push((m, base + grid.extra_cost(m)));
            continue;
        }
        let m_up = up(m);
        if grid.standable(m_up) && grid.head_ok(up(up(n))) {
            out.push((m_up, base + 1.5 + grid.extra_cost(m_up)));
            continue;
        }
        if !grid.feet_ok(m) || !grid.head_ok(up(m)) {
            continue;
        }
        for k in 1..=WATER_DROP {
            let p = add(m, [0, -k, 0]);
            if !grid.feet_ok(p) {
                break;
            }
            let c = grid.cell(p);
            if c.fluid == FLUID_WATER || grid.supported(p) {
                if k <= SAFE_DROP || c.fluid == FLUID_WATER {
                    out.push((p, base + 0.5 * f64::from(k) + grid.extra_cost(p)));
                }
                break;
            }
        }
    }
    if here.climbable || in_water {
        let u = up(n);
        if grid.feet_ok(u) && grid.head_ok(up(u)) {
            out.push((u, 1.2 + grid.extra_cost(u)));
        }
    }
    let d = down(n);
    let below = grid.cell(d);
    if (below.climbable || below.fluid == FLUID_WATER) && grid.feet_ok(d) {
        out.push((d, 1.0 + grid.extra_cost(d)));
    }
}

pub fn find(
    world: &World,
    col: &Collision,
    start: [f64; 3],
    goal: [f64; 3],
    budget: usize,
) -> Option<Path> {
    let mut grid = Grid {
        world,
        col,
        cells: HashMap::new(),
    };
    let block = |p: [f64; 3]| p.map(|c| c.floor() as i32);
    let start = block([start[0], start[1] + 1e-3, start[2]]);
    let goal_block = block(goal);
    let h = |p: [i32; 3]| {
        let d = [0, 1, 2].map(|i| f64::from(p[i] - goal_block[i]));
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let reached = |p: [i32; 3]| {
        let flat = (p[0] - goal_block[0]).abs() <= 1 && (p[2] - goal_block[2]).abs() <= 1;
        let column = p[0] == goal_block[0] && p[2] == goal_block[2];
        (flat && p[1] == goal_block[1]) || (column && (p[1] - goal_block[1]).abs() <= 1)
    };

    let mut open = BinaryHeap::new();
    let mut came: HashMap<[i32; 3], [i32; 3]> = HashMap::new();
    let mut cost: HashMap<[i32; 3], f64> = HashMap::new();
    cost.insert(start, 0.0);
    open.push(Open {
        f: h(start),
        g: 0.0,
        node: start,
    });
    let mut best = (h(start), start);
    let mut found = None;
    let mut expanded = 0;
    let mut next = Vec::new();
    while let Some(Open { g, node, .. }) = open.pop() {
        if g > cost.get(&node).copied().unwrap_or(f64::INFINITY) {
            continue;
        }
        if reached(node) {
            found = Some(node);
            break;
        }
        expanded += 1;
        if expanded > budget {
            break;
        }
        let dist = h(node);
        if dist < best.0 {
            best = (dist, node);
        }
        neighbors(&mut grid, node, &mut next);
        for &(m, step) in &next {
            let g2 = g + step;
            if g2 < cost.get(&m).copied().unwrap_or(f64::INFINITY) {
                cost.insert(m, g2);
                came.insert(m, node);
                open.push(Open {
                    f: g2 + h(m) * 1.1,
                    g: g2,
                    node: m,
                });
            }
        }
    }
    let complete = found.is_some();
    let end = found.unwrap_or(best.1);
    if end == start && !complete {
        return None;
    }
    let mut nodes = vec![end];
    let mut at = end;
    while let Some(&prev) = came.get(&at) {
        if prev == start {
            break;
        }
        nodes.push(prev);
        at = prev;
    }
    nodes.reverse();
    Some(Path { nodes, complete })
}

#[cfg(test)]
mod tests {
    use super::super::world::{Section, World};
    use super::*;
    use pumbo_protocol::ProtocolVersion;

    fn flat(key: &str) -> (std::sync::Arc<World>, &'static Collision, u32) {
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let stone = t.block("minecraft:stone").unwrap().default_state();
        let col = Collision::get(774).unwrap();
        let w = World::shared(key.into(), col.global_bits());
        for x in -1..=1 {
            for z in -1..=1 {
                let mut sections: Vec<Section> = (0..24).map(|_| Section::Single(0)).collect();
                sections[3] = Section::Single(stone);
                sections[4].apply(
                    &(0..256).map(|i| (i, stone)).collect::<Vec<_>>(),
                    col.global_bits(),
                );
                w.insert((x, z), sections, true);
            }
        }
        (w, col, stone)
    }

    #[test]
    fn walks_around_a_wall() {
        let (w, col, stone) = flat("test-path-wall");
        let mut changes = Vec::new();
        for z in 0..=3 {
            for y in 1..=2 {
                changes.push((y * 256 + z * 16 + 3, stone));
            }
        }
        w.set_blocks(0, 0, 0, &changes);
        let mut changes = Vec::new();
        for z in 13..=15 {
            for y in 1..=2 {
                changes.push((y * 256 + z * 16 + 3, stone));
            }
        }
        w.set_blocks(0, 0, -1, &changes);
        let path = find(&w, col, [0.5, 1.0, 0.5], [6.5, 1.0, 0.5], 5000).unwrap();
        assert!(path.complete);
        assert!(path.nodes.iter().all(|n| n[0] != 3 || n[2].abs() > 3));
    }

    #[test]
    fn climbs_one_block_but_not_two() {
        let (w, col, stone) = flat("test-path-step");
        let mut changes = Vec::new();
        for x in 2..=8 {
            changes.push((256 + x, stone));
        }
        for x in 5..=8 {
            changes.push((2 * 256 + x, stone));
            changes.push((3 * 256 + x, stone));
        }
        w.set_blocks(0, 0, 0, &changes);
        let path = find(&w, col, [0.5, 1.0, 0.5], [3.5, 2.0, 0.5], 2000).unwrap();
        assert!(path.complete);
        assert_eq!(path.nodes.last().unwrap()[1], 2);
        let blocked = find(&w, col, [0.5, 1.0, 0.5], [6.5, 4.0, 0.5], 2000);
        assert!(blocked.is_none_or(|p| !p.complete));
    }
}
