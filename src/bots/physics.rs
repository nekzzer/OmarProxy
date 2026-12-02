use super::{
    entities::{self, Collider},
    world::{
        Aabb, BlockAt, BlockMotion, Collision, Inside, ShapeRule, World, FLUID_LAVA, FLUID_WATER,
    },
};
use std::sync::OnceLock;

#[cfg(test)]
const HEIGHT: f64 = 1.8_f32 as f64;
const STEP: f32 = 0.6;
const GRAVITY: f64 = 0.08;
const EPS: f64 = 1e-7;
const FLUID_JUMP_DEPTH: f64 = 0.4;

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub forward: f64,
    pub strafe: f64,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
    pub using_item: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub attributes: Attributes,
    base_attributes: Attributes,
    pub gliding: bool,
    pub pose: i32,
    pub no_gravity: bool,
    pub effects: Effects,
    pub fall_distance: f64,
    pub swimming: bool,
    pub spin_attack: bool,
    pub powder_walker: bool,
    descending: bool,
    in_powder_snow: bool,
    was_in_powder_snow: bool,
    supporting_block: Option<[i32; 3]>,
    on_ground_without_support: bool,
    jump_delay: u8,
    stuck: [f64; 3],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Effects {
    pub jump_boost: Option<u8>,
    pub levitation: Option<u8>,
    pub slow_falling: bool,
    pub dolphins_grace: bool,
}

#[derive(Clone, Debug)]
pub struct Attributes {
    pub speed: f64,
    pub gravity: f64,
    pub jump_strength: f32,
    pub step_height: f32,
    pub water_efficiency: f32,
    pub movement_efficiency: f32,
    pub scale: f32,
    pub sneaking_speed: f32,
}

impl Default for Attributes {
    fn default() -> Self {
        Self {
            speed: 0.1,
            gravity: GRAVITY,
            jump_strength: 0.42,
            step_height: STEP,
            water_efficiency: 0.0,
            movement_efficiency: 0.0,
            scale: 1.0,
            sneaking_speed: 0.3,
        }
    }
}

impl Attributes {
    fn set(&mut self, name: &str, value: f64) {
        match name {
            "minecraft:movement_speed" => self.speed = value.clamp(0.0, 1024.0),
            "minecraft:gravity" => self.gravity = value.clamp(-1.0, 1.0),
            "minecraft:jump_strength" => self.jump_strength = value.clamp(0.0, 32.0) as f32,
            "minecraft:step_height" => self.step_height = value.clamp(0.0, 10.0) as f32,
            "minecraft:water_movement_efficiency" => {
                self.water_efficiency = value.clamp(0.0, 1.0) as f32
            }
            "minecraft:movement_efficiency" => {
                self.movement_efficiency = value.clamp(0.0, 1.0) as f32
            }
            "minecraft:scale" => self.scale = value.clamp(0.0625, 16.0) as f32,
            "minecraft:sneaking_speed" => self.sneaking_speed = value.clamp(0.0, 1.0) as f32,
            _ => {}
        }
    }
}

impl Body {
    pub fn set_attribute(&mut self, name: &str, base: f64, value: f64) {
        self.base_attributes.set(name, base);
        self.attributes.set(name, value);
    }

    pub fn respawn_attributes(&mut self, keep_modifiers: bool) {
        if !keep_modifiers {
            self.attributes.clone_from(&self.base_attributes);
        }
    }

    fn bounds(&self) -> Aabb {
        let pose = if self.gliding { 1 } else { self.pose };
        self.bounds_for(pose)
    }

    fn bounds_for(&self, pose: i32) -> Aabb {
        entities::bounds(
            self.pos,
            entities::player_size(pose).map(|dim| dim * self.attributes.scale),
        )
    }

    fn ctx(&self) -> Ctx {
        Ctx {
            bottom: self.pos[1],
            descending: self.descending,
            fall: self.fall_distance,
            powder_walker: self.powder_walker,
        }
    }

    pub fn moving_slowly(&self) -> bool {
        self.pose == 5 || (self.pose == 3 && !self.swimming)
    }

    fn eye_height(&self) -> f64 {
        let pose = if self.gliding { 1 } else { self.pose };
        let eye = match pose {
            1 | 3 | 4 => 0.4,
            2 => 0.2,
            5 => 1.27,
            _ => 1.62,
        };
        eye * f64::from(self.attributes.scale)
    }

    fn effective_gravity(&self) -> f64 {
        let gravity = if self.no_gravity {
            0.0
        } else {
            self.attributes.gravity
        };
        if self.effects.slow_falling && self.vel[1] <= 0.0 {
            gravity.min(0.01)
        } else {
            gravity
        }
    }

    fn stop_gliding(&mut self) {
        self.gliding = false;
        if self.pose == 1 {
            self.pose = 0;
        }
    }

    pub fn reset_pose(&mut self) {
        self.gliding = false;
        self.pose = 0;
        self.no_gravity = false;
    }

    pub fn reset_contacts(&mut self) {
        self.on_ground = false;
        self.horizontal_collision = false;
        self.supporting_block = None;
        self.on_ground_without_support = false;
        self.jump_delay = 0;
        self.stuck = [0.0; 3];
        self.fall_distance = 0.0;
    }
}

#[derive(Clone, Copy)]
struct Ctx {
    bottom: f64,
    descending: bool,
    fall: f64,
    powder_walker: bool,
}

const FULL_BLOCK: [Aabb; 1] = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
const SCAFFOLD_BOTTOM: [Aabb; 1] = [[0.0, 0.0, 0.0, 1.0, 0.125, 1.0]];
const POWDER_FALLING: [Aabb; 1] = [[0.0, 0.0, 0.0, 1.0, 0.9_f32 as f64, 1.0]];

fn shape<'a>(col: &'a Collision, state: u32, y: i32, ctx: &Ctx) -> &'a [Aabb] {
    let above = ctx.bottom > f64::from(y) + 1.0 - f64::from(1e-5_f32);
    match col.motion(state).shape_rule {
        ShapeRule::Normal => col.boxes(state),
        ShapeRule::Scaffolding { unstable_bottom } => {
            if above && !ctx.descending {
                col.boxes(state)
            } else if unstable_bottom && ctx.bottom > f64::from(y) - f64::from(1e-5_f32) {
                &SCAFFOLD_BOTTOM
            } else {
                &[]
            }
        }
        ShapeRule::PowderSnow => {
            if ctx.fall > 2.5 {
                &POWDER_FALLING
            } else if ctx.powder_walker && above && !ctx.descending {
                &FULL_BLOCK
            } else {
                &[]
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub speed: f32,
    pub vertical: Option<f64>,
}

#[derive(Clone, Copy, Default)]
pub struct Travel<'a> {
    pub rotation: [f32; 2],
    pub flight: Option<Flight>,
    pub entities: &'a [Collider],
    pub fast_lava: bool,
    pub border: Option<[f64; 4]>,
    pub rocket: bool,
}

fn shift(b: &Aabb, d: [f64; 3]) -> Aabb {
    [
        b[0] + d[0],
        b[1] + d[1],
        b[2] + d[2],
        b[3] + d[0],
        b[4] + d[1],
        b[5] + d[2],
    ]
}

fn clip(boxes: &[Aabb], b: &Aabb, axis: usize, mut d: f64) -> f64 {
    if !boxes.is_empty() && d.abs() < EPS {
        return 0.0;
    }
    let (o1, o2) = ((axis + 1) % 3, (axis + 2) % 3);
    for s in boxes {
        if s[o1 + 3] - EPS <= b[o1] || s[o1] + EPS >= b[o1 + 3] {
            continue;
        }
        if s[o2 + 3] - EPS <= b[o2] || s[o2] + EPS >= b[o2 + 3] {
            continue;
        }
        if d > 0.0 && s[axis] >= b[axis + 3] - EPS {
            d = d.min((s[axis] - b[axis + 3]).max(0.0));
        } else if d < 0.0 && s[axis + 3] <= b[axis] + EPS {
            d = d.max((s[axis + 3] - b[axis]).min(0.0));
        }
    }
    d
}

fn collect(world: &World, col: &Collision, ctx: &Ctx, area: &Aabb) -> Vec<Aabb> {
    let min = [
        area[0].floor() as i32,
        area[1].floor() as i32 - 1,
        area[2].floor() as i32,
    ];
    let max = [
        area[3].floor() as i32,
        area[4].floor() as i32,
        area[5].floor() as i32,
    ];
    let mut out = Vec::new();
    world.for_blocks(min, max, |x, y, z, at| {
        let d = [f64::from(x), f64::from(y), f64::from(z)];
        match at {
            BlockAt::Unloaded => out.push([d[0], d[1], d[2], d[0] + 1.0, d[1] + 1.0, d[2] + 1.0]),
            BlockAt::State(s) => out.extend(shape(col, s, y, ctx).iter().map(|b| shift(b, d))),
        }
    });
    out.retain(|b| intersects(b, area));
    out
}

fn intersects(a: &Aabb, b: &Aabb) -> bool {
    (0..3).all(|axis| a[axis] < b[axis + 3] && a[axis + 3] > b[axis])
}

fn expand(b: Aabb, d: [f64; 3]) -> Aabb {
    let mut expanded = b;
    for axis in 0..3 {
        expanded[axis] += d[axis].min(0.0);
        expanded[axis + 3] += d[axis].max(0.0);
    }
    expanded
}

fn sweep(boxes: &[Aabb], b: Aabb, d: [f64; 3]) -> [f64; 3] {
    let mut b = b;
    let mut done = [0.0; 3];
    let order = if d[0].abs() < d[2].abs() {
        [1, 2, 0]
    } else {
        [1, 0, 2]
    };
    for axis in order {
        if d[axis] == 0.0 {
            continue;
        }
        let m = clip(boxes, &b, axis, d[axis]);
        let mut o = [0.0; 3];
        o[axis] = m;
        b = shift(&b, o);
        done[axis] = m;
    }
    done
}

fn border_boxes(border: Option<[f64; 4]>, body: &Body) -> Vec<Aabb> {
    let Some([x0, z0, x1, z1]) = border else {
        return Vec::new();
    };
    let [x, _, z] = body.pos;
    if x < x0 || x > x1 || z < z0 || z > z1 {
        return Vec::new();
    }
    let (far, y0, y1) = (3.0e7, -1.0e4, 1.0e4);
    vec![
        [-far, y0, -far, x0, y1, far],
        [x1, y0, -far, far, y1, far],
        [-far, y0, -far, far, y1, z0],
        [-far, y0, z1, far, y1, far],
    ]
}

fn collide(
    body: &Body,
    world: &World,
    col: &Collision,
    entities: &[Collider],
    border: Option<[f64; 4]>,
    wanted: [f64; 3],
) -> [f64; 3] {
    if wanted == [0.0; 3] {
        return wanted;
    }
    let start = body.bounds();
    let reach = expand(start, wanted);
    let expanded = std::array::from_fn(|i| reach[i] + if i < 3 { -EPS } else { EPS });
    let solid = || {
        entities
            .iter()
            .filter(|e| e.solid && intersects(&expanded, &e.bounds))
            .map(|e| e.bounds)
    };
    let ctx = body.ctx();
    let walls = border_boxes(border, body);
    let mut boxes = collect(world, col, &ctx, &reach);
    boxes.extend(solid());
    boxes.extend(walls.iter().copied());
    let moved = sweep(&boxes, start, wanted);
    let landed = wanted[1] < 0.0 && wanted[1] != moved[1];
    let step_height = body.attributes.step_height;
    if step_height <= 0.0
        || !(landed || body.on_ground)
        || (wanted[0] == moved[0] && wanted[2] == moved[2])
    {
        return moved;
    }

    let base = if landed {
        shift(&start, [0.0, moved[1], 0.0])
    } else {
        start
    };
    let mut reach = expand(base, [wanted[0], f64::from(step_height), wanted[2]]);
    if !landed {
        reach[1] -= f64::from(1e-5_f32);
    }
    let mut step_boxes = collect(world, col, &ctx, &reach);
    step_boxes.extend(solid());
    step_boxes.extend(walls.iter().copied());
    let mut heights: Vec<_> = step_boxes
        .iter()
        .flat_map(|b| [b[1], b[4]])
        .map(|y| (y - base[1]) as f32)
        .filter(|&h| (0.0..=step_height).contains(&h) && h != moved[1] as f32)
        .collect();
    heights.sort_unstable_by(f32::total_cmp);
    heights.dedup();

    for height in heights {
        let mut step = sweep(&step_boxes, base, [wanted[0], f64::from(height), wanted[2]]);
        if horizontal_squared(step) > horizontal_squared(moved) {
            step[1] += base[1] - start[1];
            return step;
        }
    }
    moved
}

fn horizontal_squared(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[2] * v[2]
}

fn block_pos(pos: [f64; 3]) -> [i32; 3] {
    pos.map(|c| c.floor() as i32)
}

fn block_motion(world: &World, col: &Collision, at: [i32; 3]) -> BlockMotion {
    world
        .block_state(at)
        .map(|state| col.motion(state))
        .unwrap_or_default()
}

fn motion_below(body: &Body, world: &World, col: &Collision, offset: f32) -> BlockMotion {
    let mut below = block_pos([body.pos[0], body.pos[1] - f64::from(offset), body.pos[2]]);
    if let Some(support) = body.supporting_block {
        let motion = block_motion(world, col, support);
        if motion.high_support {
            return motion;
        }
        [below[0], below[2]] = [support[0], support[2]];
    }
    block_motion(world, col, below)
}

fn supporting_block(
    world: &World,
    col: &Collision,
    ctx: &Ctx,
    area: Aabb,
    position: [f64; 3],
) -> Option<[i32; 3]> {
    let foot = [area[0], area[1] - 1e-6, area[2], area[3], area[1], area[5]];
    let mut min = block_pos([foot[0], foot[1], foot[2]]);
    min[1] -= 1;
    let max = block_pos([foot[3], foot[4], foot[5]]);
    let mut best = None;
    world.for_blocks(min, max, |x, y, z, at| {
        let BlockAt::State(state) = at else {
            return;
        };
        let origin = [x, y, z].map(f64::from);
        if shape(col, state, y, ctx)
            .iter()
            .any(|b| intersects(&shift(b, origin), &foot))
        {
            let distance: f64 = origin
                .iter()
                .zip(position)
                .map(|(v, p)| (v + 0.5 - p).powi(2))
                .sum();
            if best.is_none_or(|(d, key, _)| distance < d || (distance == d && [y, z, x] > key)) {
                best = Some((distance, [y, z, x], [x, y, z]));
            }
        }
    });
    best.map(|(_, _, pos)| pos)
}

fn no_collision(world: &World, col: &Collision, ctx: &Ctx, entities: &[Collider], area: &Aabb) -> bool {
    collect(world, col, ctx, area).is_empty()
        && !entities
            .iter()
            .any(|e| e.solid && intersects(area, &e.bounds))
}

fn can_fall(body: &Body, world: &World, col: &Collision, entities: &[Collider], x: f64, z: f64, f: f64) -> bool {
    let b = body.bounds();
    let area = [
        b[0] + 1e-7 + x,
        b[1] - f - 1e-7,
        b[2] + 1e-7 + z,
        b[3] - 1e-7 + x,
        b[1],
        b[5] - 1e-7 + z,
    ];
    no_collision(world, col, &body.ctx(), entities, &area)
}

fn back_off_from_edge(
    body: &Body,
    world: &World,
    col: &Collision,
    entities: &[Collider],
    wanted: [f64; 3],
) -> [f64; 3] {
    let f = f64::from(body.attributes.step_height);
    let above_ground = body.on_ground
        || (body.fall_distance < f
            && !can_fall(body, world, col, entities, 0.0, 0.0, f - body.fall_distance));
    if wanted[1] > 0.0 || !above_ground {
        return wanted;
    }
    let [mut d, _, mut e] = wanted;
    let (h, i) = (0.05_f64.copysign(d), 0.05_f64.copysign(e));
    let fall = |d: f64, e: f64| can_fall(body, world, col, entities, d, e, f);
    while d != 0.0 && fall(d, 0.0) {
        if d.abs() <= 0.05 {
            d = 0.0;
            break;
        }
        d -= h;
    }
    while e != 0.0 && fall(0.0, e) {
        if e.abs() <= 0.05 {
            e = 0.0;
            break;
        }
        e -= i;
    }
    while d != 0.0 && e != 0.0 && fall(d, e) {
        d = if d.abs() <= 0.05 { 0.0 } else { d - h };
        e = if e.abs() <= 0.05 { 0.0 } else { e - i };
    }
    [d, wanted[1], e]
}

#[derive(Clone, Copy, Default)]
struct Mover<'a> {
    entities: &'a [Collider],
    border: Option<[f64; 4]>,
    careful: bool,
}

fn move_body(body: &mut Body, world: &World, col: &Collision, mover: Mover<'_>) {
    let entities = mover.entities;
    let mut wanted = body.vel;
    if body.stuck.iter().map(|v| v * v).sum::<f64>() > 1e-7 {
        wanted = std::array::from_fn(|i| wanted[i] * body.stuck[i]);
        body.stuck = [0.0; 3];
        body.vel = [0.0; 3];
    }
    if mover.careful {
        wanted = back_off_from_edge(body, world, col, entities, wanted);
    }
    let moved = collide(body, world, col, entities, mover.border, wanted);
    let applied = moved.iter().map(|v| v * v).sum::<f64>();
    let requested = wanted.iter().map(|v| v * v).sum::<f64>();
    let before = body.pos;
    if applied > EPS || requested - applied < EPS {
        for (p, delta) in body.pos.iter_mut().zip(moved) {
            *p += delta;
        }
    }
    let blocked_x = (wanted[0] - moved[0]).abs() >= f64::from(1e-5_f32);
    let blocked_z = (wanted[2] - moved[2]).abs() >= f64::from(1e-5_f32);
    let blocked_y = wanted[1] != moved[1];
    body.horizontal_collision = blocked_x || blocked_z;
    body.on_ground = blocked_y && wanted[1] < 0.0;
    if body.on_ground {
        body.fall_distance = 0.0;
    } else if moved[1] < 0.0 {
        body.fall_distance -= moved[1];
    }
    let ctx = body.ctx();
    body.supporting_block = if body.on_ground {
        let area = body.bounds();
        supporting_block(world, col, &ctx, area, body.pos).or_else(|| {
            if body.on_ground_without_support {
                return None;
            }
            let previous = shift(
                &area,
                [before[0] - body.pos[0], 0.0, before[2] - body.pos[2]],
            );
            supporting_block(world, col, &ctx, previous, body.pos)
        })
    } else {
        None
    };
    body.on_ground_without_support = body.on_ground && body.supporting_block.is_none();

    if blocked_x {
        body.vel[0] = 0.0;
    }
    if blocked_z {
        body.vel[2] = 0.0;
    }
    let on = motion_below(body, world, col, 0.2);
    if blocked_y {
        let bounce = if mover.careful { 0.0 } else { on.bounce };
        body.vel[1] = -body.vel[1].min(0.0) * f64::from(bounce);
    }
    if body.on_ground && on.bounce == 1.0 && !body.descending {
        let d = body.vel[1].abs();
        if d < 0.1 {
            let e = 0.4 + d * 0.2;
            body.vel[0] *= e;
            body.vel[2] *= e;
        }
    }
    let inside = block_motion(world, col, block_pos(body.pos));
    let factor = if inside.speed_factor != 1.0 || inside.ignores_speed_below {
        inside.speed_factor
    } else {
        motion_below(body, world, col, 0.500001).speed_factor
    };
    let factor = f64::from(factor + (1.0 - factor) * body.attributes.movement_efficiency);
    body.vel[0] *= factor;
    body.vel[2] *= factor;
}

struct FluidCell {
    pos: [i32; 3],
    motion: BlockMotion,
    depth: f64,
}

fn fluid_cells(world: &World, col: &Collision, b: &Aabb) -> Vec<FluidCell> {
    let min = block_pos([b[0] + 0.001, b[1] + 0.001, b[2] + 0.001]);
    let max = [b[3] - 0.001, b[4] - 0.001, b[5] - 0.001].map(|c| c.ceil() as i32 - 1);
    let mut fluids = Vec::new();
    let mut previous = (0, 0, BlockMotion::default());
    world.for_blocks(min, [max[0], max[1] + 1, max[2]], |x, y, z, at| {
        let current = match at {
            BlockAt::State(s) => col.motion(s),
            BlockAt::Unloaded => BlockMotion::default(),
        };
        let (px, pz, motion) = previous;
        if y > min[1] && px == x && pz == z && motion.fluid != 0 {
            let height = if motion.fluid == current.fluid {
                1.0
            } else {
                motion.fluid_height
            };
            let depth = f64::from(y - 1) + f64::from(height) - (b[1] + 0.001);
            if depth >= 0.0 {
                fluids.push(FluidCell {
                    pos: [x, y - 1, z],
                    motion,
                    depth,
                });
            }
        }
        previous = (x, z, current);
    });
    fluids.sort_unstable_by_key(|f| [f.pos[0], f.pos[1], f.pos[2]]);
    fluids
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = v.iter().map(|n| n * n).sum::<f64>().sqrt();
    if len < 1e-5 {
        [0.0; 3]
    } else {
        v.map(|n| n / len)
    }
}

fn fluid_flow(world: &World, col: &Collision, cell: &FluidCell) -> [f64; 3] {
    let mut force = [0.0; 3];
    let mut waterfall_wall = false;
    for (axis, sign) in [(0, -1), (0, 1), (2, -1), (2, 1)] {
        let mut neighbor = cell.pos;
        neighbor[axis] += sign;
        let motion = block_motion(world, col, neighbor);
        let own_height = cell.motion.fluid_height;
        let delta = if motion.fluid == cell.motion.fluid {
            own_height - motion.fluid_height
        } else if motion.fluid == 0 && !motion.blocks_motion {
            let below = block_motion(world, col, [neighbor[0], neighbor[1] - 1, neighbor[2]]);
            if below.fluid == cell.motion.fluid {
                own_height - (below.fluid_height - 8.0 / 9.0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        force[axis] += f64::from(delta) * f64::from(sign);

        if cell.motion.falling_fluid && !waterfall_wall {
            let side = if sign > 0 { 0.0 } else { 1.0 };
            waterfall_wall = [neighbor, [neighbor[0], neighbor[1] + 1, neighbor[2]]]
                .into_iter()
                .filter_map(|p| world.block_state(p))
                .any(|state| {
                    let m = col.motion(state);
                    let across = if axis == 0 { 2 } else { 0 };
                    m.fluid != cell.motion.fluid
                        && !m.ice_face
                        && col.boxes(state).iter().any(|b| {
                            b[axis] <= side
                                && b[axis + 3] >= side
                                && b[1] <= 0.0
                                && b[4] >= 1.0
                                && b[across] <= 0.0
                                && b[across + 3] >= 1.0
                        })
                });
        }
    }
    if waterfall_wall {
        force = normalize(force);
        force[1] -= 6.0;
    }
    normalize(force)
}

fn apply_currents(
    body: &mut Body,
    world: &World,
    col: &Collision,
    cells: &[FluidCell],
    fast_lava: bool,
) -> [f64; 2] {
    let mut depths = [0.0_f64; 2];
    if cells.is_empty() {
        return depths;
    }
    let mut flows = [[0.0; 3]; 2];
    let mut counts = [0_u32; 2];
    let b = body.bounds();
    let loaded = [[b[0], b[2]], [b[0], b[5]], [b[3], b[2]], [b[3], b[5]]]
        .into_iter()
        .zip([[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]])
        .all(|([x, z], [dx, dz])| {
            world.is_loaded((x + dx).floor() as i32, (z + dz).floor() as i32)
        });
    for cell in cells {
        let kind = usize::from(cell.motion.fluid == FLUID_LAVA);
        depths[kind] = depths[kind].max(cell.depth);
        if loaded {
            let weight = if depths[kind] < 0.4 {
                depths[kind]
            } else {
                1.0
            };
            let flow = fluid_flow(world, col, cell);
            counts[kind] += 1;
            for (sum, component) in flows[kind].iter_mut().zip(flow) {
                *sum += weight * component;
            }
        }
    }
    let lava_scale = if fast_lava {
        0.007
    } else {
        0.0023333333333333335
    };
    for ((flow, count), scale) in flows.into_iter().zip(counts).zip([0.014, lava_scale]) {
        if count == 0 || flow == [0.0; 3] {
            continue;
        }
        let mut push = flow.map(|v| v * scale / f64::from(count));
        if body.vel[0].abs() < 0.003
            && body.vel[2].abs() < 0.003
            && push.iter().map(|v| v * v).sum::<f64>() < 0.0045_f64.powi(2)
        {
            push = normalize(push).map(|v| v * 0.0045);
        }
        for (v, push) in body.vel.iter_mut().zip(push) {
            *v += push;
        }
    }
    depths
}

fn bubble_columns(body: &mut Body, world: &World, col: &Collision) {
    for cell in fluid_cells(world, col, &body.bounds()) {
        let [x, y, z] = cell.pos;
        if cell.motion.bubble_column == 0 {
            continue;
        }
        let surface = world
            .block_state([x, y + 1, z])
            .is_some_and(|s| col.motion(s).fluid == 0 && col.boxes(s).is_empty());
        body.vel[1] = match (cell.motion.bubble_column < 0, surface) {
            (true, true) => (body.vel[1] - 0.03).max(-0.9),
            (true, false) => (body.vel[1] - 0.03).max(-0.3),
            (false, true) => (body.vel[1] + 0.1).min(1.8),
            (false, false) => (body.vel[1] + 0.06).min(0.7),
        };
    }
}

fn angle_sin_cos(angle: f32) -> (f64, f64) {
    static SIN: OnceLock<Vec<f32>> = OnceLock::new();
    let sin = SIN.get_or_init(|| {
        (0..65536)
            .map(|i| (f64::from(i) / 10430.378350470453).sin() as f32)
            .collect()
    });
    let radians = angle * (std::f64::consts::PI / 180.0) as f32;
    let index = f64::from(radians) * 10430.378350470453;
    let lookup = |i: f64| f64::from(sin[((i as i64) & 65535) as usize]);
    (lookup(index), lookup(index + 16384.0))
}

fn accelerate(body: &mut Body, input: Input, scale: f32, speed: f32, sin: f64, cos: f64) {
    let [mut x, mut z] = [input.strafe as f32, input.forward as f32];
    let length = (x * x + z * z).sqrt();
    if length == 0.0 {
        return;
    }
    if length > 1.0 {
        x *= 1.0 / length;
        z *= 1.0 / length;
    }
    x *= 0.98 * scale;
    z *= 0.98 * scale;

    if x == 0.0 && z == 0.0 {
        return;
    }
    let length = (x * x + z * z).sqrt();
    let [x, z] = [x / length, z / length];
    let ratio = x.abs().min(z.abs()) / x.abs().max(z.abs());
    let strength = (length * (1.0 + ratio * ratio).sqrt()).min(1.0);
    let [x, z] = [f64::from(x * strength), f64::from(z * strength)];
    let scale = f64::from(speed) / (x * x + z * z).sqrt().max(1.0);
    body.vel[0] += (x * cos - z * sin) * scale;
    body.vel[2] += (z * cos + x * sin) * scale;
}

fn fluid_gravity(y: f64, gravity: f64, falling: bool, sprint: bool) -> f64 {
    if sprint || gravity == 0.0 {
        y
    } else if falling && (y - 0.005).abs() >= 0.003 && (y - gravity / 16.0).abs() < 0.003 {
        -0.003
    } else {
        y - gravity / 16.0
    }
}

fn glide_velocity(mut velocity: [f64; 3], [yaw, pitch]: [f32; 2], gravity: f64) -> [f64; 3] {
    let pitch_radians = pitch * (std::f64::consts::PI / 180.0) as f32;
    let (pitch_sin, pitch_cos) = angle_sin_cos(pitch);
    let (yaw_sin, yaw_cos) = angle_sin_cos(-yaw);
    let look = [
        f64::from(yaw_sin as f32 * pitch_cos as f32),
        f64::from(yaw_cos as f32 * pitch_cos as f32),
    ];
    let look_horizontal = look[0].hypot(look[1]);
    let speed = velocity[0].hypot(velocity[2]);
    let lift = f64::from(pitch_radians).cos().powi(2);
    velocity[1] += gravity * (-1.0 + 0.75 * lift);
    if look_horizontal > 0.0 {
        let [x, z] = look.map(|v| v / look_horizontal);
        if velocity[1] < 0.0 {
            let drag = -velocity[1] * 0.1 * lift;
            velocity[0] += x * drag;
            velocity[1] += drag;
            velocity[2] += z * drag;
        }
        if pitch_radians < 0.0 {
            let climb = -speed * pitch_sin * 0.04;
            velocity[0] -= x * climb;
            velocity[1] += climb * 3.2;
            velocity[2] -= z * climb;
        }
        velocity[0] += (x * speed - velocity[0]) * 0.1;
        velocity[2] += (z * speed - velocity[2]) * 0.1;
    }
    [
        velocity[0] * f64::from(0.99_f32),
        velocity[1] * f64::from(0.98_f32),
        velocity[2] * f64::from(0.99_f32),
    ]
}

pub fn can_start_gliding(body: &Body, world: &World, col: &Collision) -> bool {
    let [x, _, z] = block_pos(body.pos);
    !body.on_ground
        && !body.gliding
        && world.is_loaded(x, z)
        && !block_motion(world, col, block_pos(body.pos)).climbable
        && fluid_cells(world, col, &body.bounds()).is_empty()
}

fn block_effects(body: &mut Body, world: &World, col: &Collision) {
    let b = body.bounds();
    let width = b[3] - b[0];
    let d = 1e-5;
    let min = block_pos([b[0] + d, b[1] + d, b[2] + d]);
    let max = block_pos([b[3] - d, b[4] - d, b[5] - d]);
    let feet = block_pos(body.pos);
    let mut stuck = None;
    let mut powder = false;
    let mut honey = Vec::new();
    world.for_blocks(min, max, |x, y, z, at| {
        let BlockAt::State(state) = at else {
            return;
        };
        match col.motion(state).inside {
            Inside::Cobweb => stuck = Some([0.25, f64::from(0.05_f32), 0.25]),
            Inside::BerryBush => stuck = Some([f64::from(0.8_f32), 0.75, f64::from(0.8_f32)]),
            Inside::PowderSnow => {
                powder = true;
                if [x, y, z] == feet {
                    let side = f64::from(0.9_f32);
                    stuck = Some([side, 1.5, side]);
                }
            }
            Inside::Honey => honey.push([x, y, z]),
            _ => {}
        }
    });
    body.in_powder_snow |= powder;
    if let Some(stuck) = stuck {
        body.stuck = stuck;
        body.fall_distance = 0.0;
    }
    for [x, y, z] in honey {
        if body.on_ground
            || body.pos[1] > f64::from(y) + 0.9375 - 1e-7
            || body.vel[1] >= -0.08
        {
            continue;
        }
        let reach = 0.4375 + width / 2.0;
        let dx = (f64::from(x) + 0.5 - body.pos[0]).abs();
        let dz = (f64::from(z) + 0.5 - body.pos[2]).abs();
        if dx + 1e-7 > reach || dz + 1e-7 > reach {
            if body.vel[1] < -0.13 {
                let k = -0.05 / body.vel[1];
                body.vel[0] *= k;
                body.vel[2] *= k;
            }
            body.vel[1] = -0.05;
            body.fall_distance = 0.0;
        }
    }
}

fn fluid_depths(world: &World, col: &Collision, b: &Aabb) -> [f64; 2] {
    let mut depths = [0.0_f64; 2];
    for cell in fluid_cells(world, col, b) {
        let kind = usize::from(cell.motion.fluid == FLUID_LAVA);
        depths[kind] = depths[kind].max(cell.depth);
    }
    depths
}

pub fn water_contact(body: &Body, world: &World, col: &Collision) -> (bool, bool) {
    let [water, _] = fluid_depths(world, col, &body.bounds());
    if water <= 0.0 {
        return (false, false);
    }
    let eye = body.pos[1] + body.eye_height() - f64::from(0.11111111_f32);
    let at = block_pos([body.pos[0], eye, body.pos[2]]);
    let motion = block_motion(world, col, at);
    let above = block_motion(world, col, [at[0], at[1] + 1, at[2]]);
    let height = if above.fluid == motion.fluid {
        1.0
    } else {
        f64::from(motion.fluid_height)
    };
    let under = motion.fluid == FLUID_WATER && f64::from(at[1]) + height > eye;
    (true, under)
}

pub fn in_lava(body: &Body, world: &World, col: &Collision) -> bool {
    fluid_depths(world, col, &body.bounds())[1] > 0.0
}

#[derive(Clone, Debug)]
pub struct Forecast {
    pub body: Body,
    pub lava: bool,
}

pub fn forecast(
    body: &Body,
    world: &World,
    col: &Collision,
    first: Input,
    then: Input,
    travel: Travel<'_>,
    ticks: u32,
) -> Forecast {
    let mut body = body.clone();
    let mut lava = false;
    for i in 0..ticks {
        let input = if i == 0 { first } else { then };
        if !tick(&mut body, world, col, input, travel) {
            break;
        }
        lava |= in_lava(&body, world, col);
    }
    Forecast { body, lava }
}

pub fn drop_below(world: &World, col: &Collision, pos: [f64; 3], limit: i32) -> Option<f64> {
    let [x, top, z] = block_pos(pos);
    for y in (top - limit..=top).rev() {
        let state = world.block_state([x, y, z])?;
        let motion = col.motion(state);
        if motion.fluid == FLUID_LAVA {
            return None;
        }
        if motion.fluid == FLUID_WATER {
            return Some(0.0);
        }
        let surface = col
            .boxes(state)
            .iter()
            .map(|b| f64::from(y) + b[4])
            .filter(|&h| h <= pos[1] + 1e-7)
            .fold(f64::NEG_INFINITY, f64::max);
        if surface.is_finite() {
            return Some(pos[1] - surface);
        }
    }
    None
}

fn entity_pushes(body: &mut Body, world: &World, col: &Collision, entities: &[Collider]) {
    let area = body.bounds();
    if entities.is_empty() || block_motion(world, col, block_pos(body.pos)).climbable {
        return;
    }
    for entity in entities
        .iter()
        .filter(|e| e.push && intersects(&area, &e.bounds))
    {
        let dx = body.pos[0] - entity.pos[0];
        let dz = body.pos[2] - entity.pos[2];
        let largest = dx.abs().max(dz.abs());
        if largest >= f64::from(0.01_f32) {
            let distance = largest.sqrt();
            let push = f64::from(0.05_f32) / distance * (1.0 / distance).min(1.0);
            body.vel[0] += dx * push;
            body.vel[2] += dz * push;
        }
    }
}

fn look_vector([yaw, pitch]: [f32; 2]) -> [f64; 3] {
    let (pitch_sin, pitch_cos) = angle_sin_cos(pitch);
    let (yaw_sin, yaw_cos) = angle_sin_cos(-yaw);
    [
        f64::from(yaw_sin as f32 * pitch_cos as f32),
        f64::from(-(pitch_sin as f32)),
        f64::from(yaw_cos as f32 * pitch_cos as f32),
    ]
}

fn update_pose(body: &mut Body, world: &World, col: &Collision, entities: &[Collider], flying: bool) {
    if body.pose == 2 {
        return;
    }
    let wanted = if body.gliding {
        1
    } else if body.swimming {
        3
    } else if body.spin_attack {
        4
    } else if body.descending && !flying {
        5
    } else {
        0
    };
    let ctx = body.ctx();
    let fits = |pose: i32| {
        let b = body.bounds_for(pose);
        let area = std::array::from_fn(|i| b[i] + if i < 3 { 1e-7 } else { -1e-7 });
        no_collision(world, col, &ctx, entities, &area)
    };
    body.pose = if fits(wanted) {
        wanted
    } else if fits(5) {
        5
    } else {
        3
    };
}

fn update_swimming(body: &mut Body, world: &World, col: &Collision, sprint: bool) {
    let (in_water, under) = water_contact(body, world, col);
    body.swimming = if body.swimming {
        sprint && in_water
    } else {
        sprint && under && block_motion(world, col, block_pos(body.pos)).fluid == FLUID_WATER
    };
}

pub fn piston_push(body: &mut Body, world: &World, col: &Collision, entities: &[Collider], delta: [f64; 3]) {
    let delta = delta.map(|v| v.clamp(-0.51, 0.51));
    let moved = collide(body, world, col, entities, None, delta);
    for (p, d) in body.pos.iter_mut().zip(moved) {
        *p += d;
    }
}

pub fn riptide(
    body: &mut Body,
    world: &World,
    col: &Collision,
    entities: &[Collider],
    rotation: [f32; 2],
    strength: f32,
) {
    let [yaw, pitch] = rotation.map(|a| a * (std::f64::consts::PI / 180.0) as f32);
    let h = -yaw.sin() * pitch.cos();
    let k = -pitch.sin();
    let l = yaw.cos() * pitch.cos();
    let m = (h * h + k * k + l * l).sqrt();
    if m > 0.0 {
        for (v, d) in body.vel.iter_mut().zip([h, k, l]) {
            *v += f64::from(d * strength / m);
        }
    }
    if body.on_ground {
        let lift = collide(body, world, col, entities, None, [0.0, f64::from(1.1999999_f32), 0.0]);
        body.pos[1] += lift[1];
        body.on_ground = false;
    }
}

fn rocket_boost(body: &mut Body, rotation: [f32; 2]) {
    let look = look_vector(rotation);
    for (v, l) in body.vel.iter_mut().zip(look) {
        *v += l * 0.1 + (l * 1.5 - *v) * 0.5;
    }
}

pub fn tick(
    body: &mut Body,
    world: &World,
    col: &Collision,
    input: Input,
    travel: Travel<'_>,
) -> bool {
    let Travel {
        rotation,
        flight,
        entities,
        fast_lava,
        border,
        rocket,
    } = travel;
    let [x, _, z] = block_pos(body.pos);
    if !world.is_loaded(x, z) {
        if flight.is_some() {
            body.vel = [0.0; 3];
        }
        return false;
    }
    body.descending = input.sneak;
    body.was_in_powder_snow = body.in_powder_snow;
    body.in_powder_snow = false;
    let mover = Mover {
        entities,
        border,
        careful: input.sneak && flight.is_none(),
    };
    if flight.is_none() {
        update_swimming(body, world, col, input.sprint);
    } else {
        body.swimming = false;
        body.fall_distance = 0.0;
    }
    if rocket && body.gliding {
        rocket_boost(body, rotation);
    }
    let [water, lava] = if flight.is_none() {
        let cells = fluid_cells(world, col, &body.bounds());
        apply_currents(body, world, col, &cells, fast_lava)
    } else {
        body.stop_gliding();
        [0.0, 0.0]
    };
    if water > 0.0 {
        body.fall_distance = 0.0;
    } else if lava > 0.0 {
        body.fall_distance *= 0.5;
    }
    if horizontal_squared(body.vel) < 9e-6 {
        body.vel[0] = 0.0;
        body.vel[2] = 0.0;
    }
    if body.vel[1].abs() < 0.003 {
        body.vel[1] = 0.0;
    }
    let (sin, cos) = angle_sin_cos(rotation[0]);
    let below = motion_below(body, world, col, 0.500001);
    let inside = block_motion(world, col, block_pos(body.pos));
    let submerged = water > 0.0 || lava > 0.0;
    if body.gliding && !submerged {
        if inside.climbable || body.on_ground {
            body.stop_gliding();
        } else {
            body.vel = glide_velocity(body.vel, rotation, body.effective_gravity());
            move_body(body, world, col, mover);
            bubble_columns(body, world, col);
            block_effects(body, world, col);
            entity_pushes(body, world, col, entities);
            if body.on_ground {
                body.stop_gliding();
            }
            update_pose(body, world, col, entities, false);
            return true;
        }
    }

    body.jump_delay = body.jump_delay.saturating_sub(1);
    if let Some(flight) = flight {
        if let Some(vertical) = flight.vertical {
            body.vel[1] = vertical;
        }
        body.jump_delay = 0;
    } else if input.jump {
        if submerged && (!body.on_ground || water.max(lava) > FLUID_JUMP_DEPTH) {
            body.vel[1] += f64::from(0.04_f32);
        } else if body.on_ground && body.jump_delay == 0 {
            let factor = if inside.jump_factor == 1.0 {
                below.jump_factor
            } else {
                inside.jump_factor
            };
            let boost = body
                .effects
                .jump_boost
                .map_or(0.0, |amp| 0.1 * f32::from(amp + 1));
            let power = body.attributes.jump_strength * factor + boost;
            if power > 1e-5 {
                body.vel[1] = body.vel[1].max(f64::from(power));
                if input.sprint {
                    body.vel[0] -= sin * 0.2;
                    body.vel[2] += cos * 0.2;
                }
            }
            body.jump_delay = 10;
        }
    } else {
        body.jump_delay = 0;
    }

    if flight.is_none() && body.swimming && water > 0.0 {
        let look = look_vector(rotation)[1];
        let rate = if look < -0.2 { 0.085 } else { 0.06 };
        let head = block_pos([body.pos[0], body.pos[1] + 0.9, body.pos[2]]);
        if look <= 0.0 || input.jump || block_motion(world, col, head).fluid != 0 {
            body.vel[1] += (look - body.vel[1]) * rate;
        }
    }

    let friction = if body.on_ground { below.friction } else { 1.0 };
    let sprint_factor = if input.sprint {
        1.0 + f64::from(0.3_f32)
    } else {
        1.0
    };
    let movement_speed = (body.attributes.speed * sprint_factor) as f32;
    let water_efficiency =
        body.attributes.water_efficiency * if body.on_ground { 1.0 } else { 0.5 };
    let speed = if water > 0.0 {
        0.02 + (movement_speed - 0.02) * water_efficiency
    } else if lava > 0.0 {
        0.02
    } else if body.on_ground {
        movement_speed * (0.21600002 / (friction * friction * friction))
    } else if let Some(flight) = flight {
        flight.speed * if input.sprint { 2.0 } else { 1.0 }
    } else if input.sprint {
        0.025999999
    } else {
        0.02
    };
    let falling = body.vel[1] <= 0.0;
    let fluid_gravity_now = body.effective_gravity();
    let mut input_scale = 1.0_f32;
    if input.using_item {
        input_scale *= 0.2;
    }
    if body.moving_slowly() {
        input_scale *= body.attributes.sneaking_speed;
    }
    accelerate(body, input, input_scale, speed, sin, cos);
    if flight.is_none() && !submerged && inside.climbable {
        body.fall_distance = 0.0;
        let limit = f64::from(0.15_f32);
        body.vel[0] = body.vel[0].clamp(-limit, limit);
        body.vel[2] = body.vel[2].clamp(-limit, limit);
        body.vel[1] = body.vel[1].max(-limit);
        let scaffolding = matches!(inside.shape_rule, ShapeRule::Scaffolding { .. });
        if body.vel[1] < 0.0 && !scaffolding && input.sneak {
            body.vel[1] = 0.0;
        }
    }

    let prev_y = body.pos[1];
    let flight_velocity = body.vel[1];
    move_body(body, world, col, mover);
    let climbing = flight.is_none()
        && (body.horizontal_collision || input.jump)
        && block_motion(world, col, block_pos(body.pos)).climbable;
    let powder_climb = flight.is_none()
        && (body.horizontal_collision || input.jump)
        && body.was_in_powder_snow
        && body.powder_walker;
    if (climbing && (water > 0.0 && body.horizontal_collision || !submerged))
        || (powder_climb && !submerged)
    {
        body.vel[1] = 0.2;
    }

    if water > 0.0 {
        let drag = if input.sprint { 0.9_f32 } else { 0.8_f32 };
        let drag = if body.effects.dolphins_grace {
            0.96
        } else {
            drag + (0.54600006 - drag) * water_efficiency
        };
        let drag = f64::from(drag);
        body.vel[0] *= drag;
        body.vel[2] *= drag;
        body.vel[1] = fluid_gravity(
            body.vel[1] * f64::from(0.8_f32),
            fluid_gravity_now,
            falling,
            input.sprint,
        );
    } else if lava > 0.0 {
        body.vel[0] *= 0.5;
        body.vel[2] *= 0.5;
        body.vel[1] = if lava <= FLUID_JUMP_DEPTH {
            fluid_gravity(
                body.vel[1] * f64::from(0.8_f32),
                fluid_gravity_now,
                falling,
                input.sprint,
            )
        } else {
            body.vel[1] * 0.5
        } - fluid_gravity_now / 4.0;
    } else {
        let drag = f64::from(friction * 0.91);
        body.vel[0] *= drag;
        body.vel[2] *= drag;
        body.vel[1] = if flight.is_some() {
            flight_velocity * 0.6
        } else if let Some(amp) = body.effects.levitation {
            let vy = body.vel[1];
            (vy + (0.05 * f64::from(amp + 1) - vy) * 0.2) * f64::from(0.98_f32)
        } else {
            (body.vel[1] - body.effective_gravity()) * f64::from(0.98_f32)
        };
    }

    if submerged && body.horizontal_collision {
        let [dx, dy, dz] = body.vel;
        let free = shift(
            &body.bounds(),
            [dx, dy + f64::from(STEP) - body.pos[1] + prev_y, dz],
        );
        if no_collision(world, col, &body.ctx(), entities, &free)
            && fluid_cells(world, col, &free).is_empty()
        {
            body.vel[1] = f64::from(0.3_f32);
        }
    }
    if flight.is_none() {
        bubble_columns(body, world, col);
    }
    block_effects(body, world, col);
    entity_pushes(body, world, col, entities);
    update_pose(body, world, col, entities, flight.is_some());
    true
}

#[cfg(test)]
mod tests {
    use super::super::world::{Section, World};
    use super::*;
    use pumbo_protocol::ProtocolVersion;

    fn tick(
        body: &mut Body,
        world: &World,
        col: &Collision,
        yaw: f32,
        input: Input,
        flight: Option<Flight>,
    ) -> bool {
        super::tick(
            body,
            world,
            col,
            input,
            Travel {
                rotation: [yaw, 0.0],
                flight,
                ..Travel::default()
            },
        )
    }

    fn flat(key: &str, protocol: i32, ground: &str) -> std::sync::Arc<World> {
        let t = pumbo_data::tables(ProtocolVersion(protocol)).unwrap();
        let ground = t.block(ground).unwrap().default_state();
        let col = Collision::get(protocol).unwrap();
        let w = World::shared(key.into(), col.global_bits());
        for x in -1..=1 {
            for z in -1..=1 {
                let mut sections: Vec<Section> = (0..24).map(|_| Section::Single(0)).collect();
                sections[3] = Section::Single(ground);
                sections[4].apply(
                    &(0..256).map(|i| (i, ground)).collect::<Vec<_>>(),
                    col.global_bits(),
                );
                w.insert((x, z), sections, true);
            }
        }
        w
    }

    #[test]
    fn falls_and_lands_on_floor() {
        let w = flat("test-fall", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let mut b = Body {
            pos: [0.5, 10.0, 0.5],
            ..Body::default()
        };
        for _ in 0..100 {
            assert!(tick(&mut b, &w, col, 0.0, Input::default(), None));
        }
        assert!((b.pos[1] - 1.0).abs() < 1e-9, "y={}", b.pos[1]);
        assert!(b.on_ground);
        assert_eq!((b.vel[0], b.vel[2]), (0.0, 0.0));
    }

    #[test]
    fn knockback_slides_and_stops() {
        let w = flat("test-slide", 777, "minecraft:stone");
        let col = Collision::get(777).unwrap();
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.4, 0.0, 0.0],
            on_ground: true,
            ..Body::default()
        };
        for _ in 0..40 {
            tick(&mut b, &w, col, 0.0, Input::default(), None);
        }
        assert!(b.pos[0] > 1.0 && b.pos[0] < 2.0, "x={}", b.pos[0]);
        assert_eq!(b.vel[0], 0.0);
        assert!((b.pos[1] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn waits_for_unloaded_chunk() {
        let w = flat("test-unloaded", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let mut b = Body {
            pos: [100.5, 50.0, 0.5],
            ..Body::default()
        };
        assert!(!tick(&mut b, &w, col, 0.0, Input::default(), None));
        assert_eq!(b.pos[1], 50.0);
    }

    #[test]
    fn drag_uses_the_ground_state_at_the_start_of_the_tick() {
        let w = flat("test-ice-friction", 777, "minecraft:ice");
        let col = Collision::get(777).unwrap();
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.4, 0.0, 0.0],
            on_ground: true,
            ..Body::default()
        };

        tick(&mut b, &w, col, 0.0, Input::default(), None);

        assert!(!b.on_ground);
        assert!((b.vel[0] - 0.4 * f64::from(0.98_f32 * 0.91)).abs() < 1e-9);
    }

    #[test]
    fn walking_off_a_ledge_clears_ground_contact() {
        let w = flat("test-ledge", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let removed = (1..16).map(|x| (x, 0)).collect::<Vec<_>>();
        w.set_blocks(0, 0, 0, &removed);
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.85, -0.08, 0.0],
            on_ground: true,
            ..Body::default()
        };

        tick(&mut b, &w, col, 0.0, Input::default(), None);

        assert!(b.on_ground);
        tick(&mut b, &w, col, 0.0, Input::default(), None);
        assert!(!b.on_ground);
        assert!(b.pos[1] < 1.0);
    }

    #[test]
    fn steps_onto_carpet_under_a_low_ceiling() {
        let w = flat("test-low-ceiling", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let stone = t.block("minecraft:stone").unwrap().default_state();
        let carpet = t.block("minecraft:white_carpet").unwrap().default_state();
        w.set_blocks(0, 0, 0, &[(256 + 1, carpet), (3 * 256 + 1, stone)]);
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.35, -0.08, 0.0],
            on_ground: true,
            ..Body::default()
        };

        tick(&mut b, &w, col, 0.0, Input::default(), None);

        assert!((b.pos[0] - 0.85).abs() < 1e-9);
        assert!((b.pos[1] - 1.0625).abs() < 1e-9);
        assert!(b.on_ground);
        assert!(!b.horizontal_collision);
    }

    #[test]
    fn walls_block_and_step_up_works() {
        let w = flat("test-wall", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let stone = t.block("minecraft:stone").unwrap().default_state();
        let slab = t
            .block_state(
                "minecraft:stone_slab",
                &[("type", "bottom"), ("waterlogged", "false")],
            )
            .unwrap();

        w.set_blocks(
            0,
            0,
            0,
            &[(256 + 2, slab), (256 + 5, stone), (512 + 5, stone)],
        );
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            on_ground: true,
            ..Body::default()
        };
        let mut top: f64 = 0.0;
        for _ in 0..60 {
            b.vel[0] = 0.2;
            tick(&mut b, &w, col, 0.0, Input::default(), None);
            top = top.max(b.pos[1]);
        }
        assert!(
            (top - 1.5).abs() < 1e-6,
            "never stepped onto the slab: {top}"
        );
        assert!((b.pos[0] - 4.7).abs() < 1e-6, "x={}", b.pos[0]);
        assert!((b.pos[1] - 1.0).abs() < 1e-6, "y={}", b.pos[1]);
        assert!(b.horizontal_collision);
    }

    #[test]
    fn ground_acceleration_matches_vanilla_and_sprinting() {
        let w = flat("test-acceleration", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        for (sprint, expected) in [(false, 0.098), (true, 0.1274)] {
            let mut b = Body {
                pos: [0.5, 1.0, 0.5],
                vel: [0.0, -0.08, 0.0],
                on_ground: true,
                ..Body::default()
            };
            let input = Input {
                forward: 1.0,
                sprint,
                ..Input::default()
            };
            tick(&mut b, &w, col, 0.0, input, None);
            assert!((b.pos[2] - 0.5 - expected).abs() < 1e-7, "z={}", b.pos[2]);
        }
    }

    #[test]
    fn ice_reduces_ground_acceleration() {
        let w = flat("test-ice-acceleration", 774, "minecraft:ice");
        let col = Collision::get(774).unwrap();
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.0, -0.08, 0.0],
            on_ground: true,
            ..Body::default()
        };
        let input = Input {
            forward: 1.0,
            ..Input::default()
        };
        tick(&mut b, &w, col, 0.0, input, None);
        assert!((b.pos[2] - 0.5 - 0.02249063).abs() < 1e-7, "z={}", b.pos[2]);
    }

    #[test]
    fn sprint_jump_uses_ground_acceleration_then_air_control() {
        let w = flat("test-sprint-jump", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.0, -0.08, 0.0],
            on_ground: true,
            ..Body::default()
        };
        let input = Input {
            forward: 1.0,
            jump: true,
            sprint: true,
            ..Input::default()
        };
        tick(&mut b, &w, col, 0.0, input, None);
        assert!(!b.on_ground);
        assert!((b.pos[1] - 1.42).abs() < 1e-7);
        assert!((b.pos[2] - 0.8274).abs() < 1e-7);
        let next_z = b.pos[2] + b.vel[2] + 0.02548;
        tick(&mut b, &w, col, 0.0, input, None);
        assert!((b.pos[2] - next_z).abs() < 1e-7);
    }

    #[test]
    fn water_level_controls_contact_and_swimming() {
        let w = flat("test-water", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let water = t.block_state("minecraft:water", &[("level", "7")]).unwrap();
        w.set_blocks(0, 0, 0, &[(256, water)]);
        let mut b = Body {
            pos: [0.5, 1.2, 0.5],
            ..Body::default()
        };
        tick(&mut b, &w, col, 0.0, Input::default(), None);
        assert!((b.vel[1] + 0.0784).abs() < 1e-8);

        let water = t.block_state("minecraft:water", &[("level", "0")]).unwrap();
        w.set_blocks(0, 0, 0, &[(256, water)]);
        b.vel = [0.0; 3];
        let input = Input {
            jump: true,
            ..Input::default()
        };
        tick(&mut b, &w, col, 0.0, input, None);
        assert!((b.pos[1] - 1.24).abs() < 1e-8);
        assert!((b.vel[1] - 0.027).abs() < 1e-8);
    }

    #[test]
    fn creative_flight_sweeps_upward_and_damps_vertical_motion() {
        let w = flat("test-flight", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let stone = t.block("minecraft:stone").unwrap().default_state();
        w.set_blocks(0, 0, 0, &[(4 * 256, stone)]);
        let mut b = Body {
            pos: [0.5, 2.0, 0.5],
            ..Body::default()
        };
        let flight = Flight {
            speed: 0.05,
            vertical: Some(0.25),
        };
        tick(&mut b, &w, col, 0.0, Input::default(), Some(flight));
        assert!((b.pos[1] - (4.0 - HEIGHT)).abs() < 1e-8);
        assert!((b.vel[1] - 0.15).abs() < 1e-8);
    }
    #[test]
    fn currents_follow_fluid_gradient_and_waterfalls_pull_down() {
        let w = flat("test-current", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let water = |level| {
            t.block_state("minecraft:water", &[("level", level)])
                .unwrap()
        };
        w.set_blocks(0, 0, 0, &[(256, water("0")), (257, water("6"))]);
        let mut b = Body {
            pos: [0.5, 1.2, 0.5],
            ..Body::default()
        };
        tick(&mut b, &w, col, 0.0, Input::default(), None);
        assert!((b.pos[0] - 0.514).abs() < 1e-9);

        let stone = t.block("minecraft:stone").unwrap().default_state();
        w.set_blocks(0, 0, 0, &[(256, water("8")), (257, stone)]);
        b.pos = [0.5, 1.2, 0.5];
        b.vel = [0.01, 0.0, 0.0];
        tick(&mut b, &w, col, 0.0, Input::default(), None);
        assert!((b.pos[1] - 1.186).abs() < 1e-9);
    }

    #[test]
    fn bubble_column_surface_adds_vertical_velocity() {
        let w = flat("test-bubble", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let bubble = t
            .block_state("minecraft:bubble_column", &[("drag", "false")])
            .unwrap();
        w.set_blocks(0, 0, 0, &[(256, bubble)]);
        let mut b = Body {
            pos: [0.5, 1.2, 0.5],
            ..Body::default()
        };
        tick(&mut b, &w, col, 0.0, Input::default(), None);
        assert!((b.vel[1] - 0.095).abs() < 1e-9);
    }

    #[test]
    fn elytra_turns_toward_view_and_uses_shorter_bounds() {
        let w = flat("test-glide", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let t = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        let stone = t.block("minecraft:stone").unwrap().default_state();
        w.set_blocks(0, 0, 0, &[(512 + 1, stone)]);
        let mut b = Body {
            pos: [0.5, 1.2, 0.5],
            vel: [1.0, 0.0, 0.0],
            gliding: true,
            ..Body::default()
        };
        tick(&mut b, &w, col, 0.0, Input::default(), None);
        assert!(b.gliding && !b.horizontal_collision);
        assert!((b.pos[0] - 1.391).abs() < 1e-7);
        assert!((b.pos[1] - 1.18236).abs() < 1e-7);
        assert!((b.pos[2] - 0.600782).abs() < 1e-7);
    }

    #[test]
    fn solid_entities_clip_motion_and_living_entities_push() {
        let w = flat("test-entity-physics", 774, "minecraft:stone");
        let col = Collision::get(774).unwrap();
        let mut b = Body {
            pos: [0.5, 1.0, 0.5],
            vel: [0.5, 0.0, 0.0],
            ..Body::default()
        };
        let boat = [1.5, 1.0, 0.5];
        let entities = [Collider {
            pos: boat,
            bounds: entities::bounds(boat, [1.375, 0.5625]),
            solid: true,
            push: false,
        }];
        super::tick(
            &mut b,
            &w,
            col,
            Input::default(),
            Travel {
                entities: &entities,
                ..Travel::default()
            },
        );
        assert!(b.horizontal_collision);
        assert!((b.pos[0] - 0.5125).abs() < 1e-7);
        assert_eq!(b.vel[0], 0.0);

        let player = [0.9, 1.0, 0.5];
        let entities = [Collider {
            pos: player,
            bounds: entities::bounds(player, [0.6, 1.8]),
            solid: false,
            push: true,
        }];
        super::tick(
            &mut b,
            &w,
            col,
            Input::default(),
            Travel {
                entities: &entities,
                ..Travel::default()
            },
        );
        assert!(!b.horizontal_collision);
        let expected = -(player[0] - b.pos[0]).sqrt() * f64::from(0.05_f32);
        assert!((b.vel[0] - expected).abs() < 1e-9);
    }
}
