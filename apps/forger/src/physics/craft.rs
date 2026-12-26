//! Rafts, ships and carts: what players built around a helm moves as one body
//! as long as somebody is on it. Left alone it becomes blocks of the world again,
//! `mooring.rs` lets those ride the waves.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::bodies::{Bodies, Body, Impact};
use super::flow::Flow;
use super::rig::Rig;
use super::structure::Group;
use super::{centre, step, Cell, SIDES};
use crate::block;
use crate::math::*;
use crate::world::{World, SEA_LEVEL};

const GRAVITY: f32 = 24.0;
/// Blocks of the largest craft.
pub const LARGEST: usize = 96;
const QUARTER: f32 = core::f32::consts::FRAC_PI_2;
/// How fast a cart climbs a block, in blocks per second.
const CLIMB: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    TooLarge = 0,
    TooHeavy = 1,
    NoWheels = 2,
    NoRails = 3,
}

impl Refusal {
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::TooLarge, Self::TooHeavy, Self::NoWheels, Self::NoRails].get(n as usize).copied()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rider {
    pub person: u32,
    /// Where the feet are, given in the place where the craft was built.
    pub seat: V3,
}

impl Craft {
    /// Goes over water, not on wheels.
    pub fn is_ship(&self) -> bool {
        self.wheels == 0
    }
}

pub struct Craft {
    /// The first one steers.
    pub riders: Vec<Rider>,
    ahead: V3,
    yaw: f32,
    vel: V3,
    turning: f32,
    /// What the first rider wants: forward and to the right, from -1 to 1.
    wish: [f32; 2],
    wheels: usize,
    rig: Rig,
    /// To the right, in radians.
    lean: f32,
    /// How the waves hold it: to the right and with the bow up, in radians.
    rock: [f32; 2],
    mass: f32,
    grounded: bool,
    /// Centimetres of ice at the bow.
    ice: f32,
}

/// Materials that belong to a craft. The ground does not come along.
fn joins(id: block::Id) -> bool {
    matches!(
        block::item(id),
        block::SAIL | block::WOOD_PLANKS | block::WOOD_LOG | block::GLASS | block::RED_GLASS..=block::AMBER_GLASS | block::BRICK | block::WORKBENCH | block::HELM | block::WHEEL
    ) || block::item(id) == block::TORCH
        || block::is_electric(id)
}

/// Weight of a block, where water in its place weighs one.
fn weight(id: block::Id) -> f32 {
    match block::item(id) {
        id if block::is_slim(id) => 0.0,
        block::WOOD_PLANKS | block::WOOD_LOG | block::HELM | block::WORKBENCH => 0.45,
        block::WHEEL => 0.7,
        block::SAIL => 0.05,
        block::GLASS | block::RED_GLASS..=block::AMBER_GLASS | block::LAMP => 0.9,
        _ => 2.0,
    }
}

fn at(world: &World, [x, y, z]: Cell) -> block::Id {
    world.get_block(x, y, z)
}

pub(super) fn heading(yaw: f32) -> Turn {
    let (s, c) = sin_cos(yaw);
    Turn::facing([s, 0.0, -c])
}

/// Tilt around an axis of the craft: to the right around the way ahead, with
/// the bow up around the way to the right.
pub(super) fn leaning(turn: Turn, axis: V3, by: f32) -> Turn {
    let (s, c) = sin_cos(by);
    let roll = |v: V3| {
        let keel = scale(axis, dot(axis, v));
        add(keel, add(scale(sub(v, keel), c), scale(cross(axis, v), s)))
    };
    Turn([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| turn.apply(roll(axis))))
}

/// Everything that hangs together with the helm.
pub(super) fn gather(world: &World, helm: Cell) -> Result<Group, Refusal> {
    let mut parts = alloc::vec![(helm, at(world, helm))];
    let mut seen = BTreeSet::from([helm]);
    let mut next = 0;
    while let Some(&(cell, _)) = parts.get(next) {
        next += 1;
        for side in SIDES {
            let cell = step(cell, side);
            let id = at(world, cell);
            if joins(id) && seen.insert(cell) {
                parts.push((cell, id));
            }
        }
        if parts.len() > LARGEST {
            return Err(Refusal::TooLarge);
        }
    }
    Ok(parts)
}

/// How far level water lifts it from where its blocks are. `None` if that is no
/// place to float: it stands on land, or is too heavy.
pub(super) fn buoyancy(parts: &[(Cell, block::Id)]) -> Option<f32> {
    let mass: f32 = parts.iter().map(|(_, id)| weight(*id)).sum();
    let hull = || parts.iter().filter(|(_, id)| block::is_solid(*id) && block::item(*id) != block::SAIL);
    let immersed = |up: f32| hull().map(|(c, _)| ((SEA_LEVEL + 1 - c[1]) as f32 - up).clamp(0.0, 1.0)).sum::<f32>();
    let (mut low, mut high) = (-0.6, 3.0);
    if !light(parts) || immersed(low) < mass || immersed(high) > mass {
        return None;
    }
    for _ in 0..16 {
        let middle = (low + high) * 0.5;
        if immersed(middle) > mass { low = middle } else { high = middle }
    }
    Some(low)
}

/// Whether water could carry it.
fn light(parts: &[(Cell, block::Id)]) -> bool {
    let mass: f32 = parts.iter().map(|(_, id)| weight(*id)).sum();
    let volume = parts.iter().filter(|(_, id)| block::is_solid(*id) && block::item(*id) != block::SAIL).count() as f32;
    mass <= volume * 0.92
}

/// How the waves would lay something of this many blocks: to the right and with
/// the bow up. Only waves as long as itself move it.
pub(super) fn slope(world: &World, at: V3, ahead: V3, blocks: usize) -> [f32; 2] {
    let reach = sqrt(blocks as f32).clamp(3.0, 9.0) * 0.5;
    let over = |way: V3| {
        let lift = |by: f32| world.swell(at[0] + way[0] * by, at[2] + way[2] * by);
        atan2(lift(reach) - lift(-reach), 2.0 * reach)
    };
    [-over(cross(ahead, [0.0, 1.0, 0.0])), over(ahead)]
}

/// Whether what a helm belongs to lies in water, which carries it.
pub fn afloat(world: &World, parts: &[(Cell, block::Id)]) -> bool {
    parts.iter().any(|(_, id)| *id == block::HELM)
        && parts.iter().any(|(c, _)| SIDES.iter().any(|&side| at(world, step(*c, side)) == block::WATER))
}

impl Bodies {
    /// Step on the craft around this helm and take the wheel. `look` is where
    /// its bow is from now on.
    pub fn board(&mut self, world: &mut World, flow: &mut Flow, person: u32, helm: Cell, look: V3) -> Result<(), Refusal> {
        let parts = gather(world, helm)?;
        let wheels = parts.iter().filter(|(_, id)| *id == block::WHEEL).count();
        let mass: f32 = parts.iter().map(|(_, id)| weight(*id)).sum();
        if wheels < 2 {
            if !afloat(world, &parts) {
                return Err(Refusal::NoWheels);
            }
            if !light(&parts) {
                return Err(Refusal::TooHeavy);
            }
        }
        let cells: Vec<Cell> = parts.iter().map(|(c, _)| *c).collect();
        let lies = self.moored.lies(helm);
        for &[x, y, z] in &cells {
            world.set_block(x, y, z, block::AIR);
        }
        // Water closes at once where the hull was.
        while let Some(&[x, y, z]) = cells.iter().find(|&&c| {
            c[1] <= SEA_LEVEL && at(world, c) == block::AIR && SIDES[1..].iter().any(|&side| at(world, step(c, side)) == block::WATER)
        }) {
            world.set_block(x, y, z, block::WATER);
        }
        self.collapse(world, flow, &cells, [0.0, 0.0, 1.0]);

        let ahead = if look[0].abs() > look[2].abs() { [look[0].signum(), 0.0, 0.0] } else { [0.0, 0.0, if look[2] > 0.0 { 1.0 } else { -1.0 }] };
        // Behind the helm if there is a deck, else on top of it.
        let behind = [helm[0] - ahead[0] as i32, helm[1], helm[2] - ahead[2] as i32];
        let part = |c: Cell| parts.iter().any(|(p, id)| *p == c && block::is_solid(*id));
        let deck = part([behind[0], behind[1] - 1, behind[2]]) && !part(behind) && !part([behind[0], behind[1] + 1, behind[2]]);
        let stand = if deck { behind } else { [helm[0], helm[1] + 1, helm[2]] };
        let sum = cells.iter().fold([0; 3], |s: Cell, c| [s[0] + c[0], s[1], s[2] + c[2]]);
        let n = cells.len() as i32;
        let pivot = [sum[0].div_euclid(n) as f32 + 0.5, helm[1] as f32, sum[2].div_euclid(n) as f32 + 0.5];
        let mut rig = Rig::default();
        for s in parts.iter().filter_map(|(_, id)| block::set(*id)).filter(|s| s.item == block::SAIL) {
            // Even directions look north and south.
            let across = (s.direction & 1 == 0) == (ahead[2] != 0.0);
            *(if across { &mut rig.across } else { &mut rig.along }) += 1;
        }
        let craft = Craft {
            riders: alloc::vec![Rider { person, seat: sub(centre(stand), [0.0, 0.5, 0.0]) }],
            ahead,
            yaw: 0.0,
            vel: [0.0; 3],
            turning: 0.0,
            wish: [0.0; 2],
            wheels,
            rig,
            lean: 0.0,
            rock: [0.0; 2],
            mass: mass.max(0.1),
            grounded: false,
            ice: 0.0,
        };
        let id = self.number();
        let mut body = Body::shown(id, pivot, None, parts);
        body.craft = Some(craft);
        // It goes on from where the waves hold it now.
        if let Some(moved) = lies.filter(|moved| !body.stuck(|x, y, z| world.is_solid(x, y, z), *moved, &Turn::NONE)) {
            body.moved = moved;
        }
        self.bodies.push(body);
        Ok(())
    }

    /// Join somebody on a craft, standing on one of its blocks.
    pub fn join(&mut self, person: u32, body: u32, on: Cell) -> bool {
        if self.riding(person).is_some() {
            return false;
        }
        let Some(body) = self.bodies.iter_mut().find(|b| b.id == body) else { return false };
        let solid = |c: Cell| body.parts.iter().any(|(p, id)| *p == c && block::is_solid(*id));
        let mut on = on;
        while solid([on[0], on[1] + 1, on[2]]) {
            on[1] += 1;
        }
        let free = solid(on);
        let seat = add(centre(on), [0.0, 0.5, 0.0]);
        let Some(craft) = body.craft.as_mut().filter(|c| free && c.riders.iter().all(|r| length(sub(r.seat, seat)) > 0.6)) else {
            return false;
        };
        craft.riders.push(Rider { person, seat });
        true
    }

    pub fn leave(&mut self, person: u32) {
        for craft in self.bodies.iter_mut().filter_map(|b| b.craft.as_mut()) {
            // Who follows at the helm begins with calm hands.
            if craft.riders.first().is_some_and(|r| r.person == person) {
                craft.wish = [0.0; 2];
            }
            craft.riders.retain(|r| r.person != person);
        }
    }

    pub fn steer(&mut self, person: u32, wish: [f32; 2]) {
        for craft in self.bodies.iter_mut().filter_map(|b| b.craft.as_mut()) {
            if craft.riders.first().is_some_and(|r| r.person == person) {
                craft.wish = wish;
            }
        }
    }

    /// Body and seat of somebody on a craft.
    pub fn riding(&self, person: u32) -> Option<(&Body, V3)> {
        self.bodies.iter().find_map(|b| {
            let rider = b.craft.as_ref()?.riders.iter().find(|r| r.person == person)?;
            Some((b, rider.seat))
        })
    }

    /// The block of a craft somebody looks at.
    pub fn craft_in_view(&self, eye: V3, ray: V3, reach: f32) -> Option<(u32, Cell)> {
        (1..=(reach * 8.0) as i32).find_map(|i| {
            let p = add(eye, scale(ray, i as f32 / 8.0));
            self.bodies.iter().filter(|b| b.tips.is_none()).find_map(|b| {
                let hit = b.parts.iter().find(|(c, id)| {
                    let d = sub(p, b.place(*c));
                    block::is_solid(*id) && d.iter().all(|v| v.abs() < 0.5)
                })?;
                Some((b.id, hit.0))
            })
        })
    }

    /// Move all crafts. `here` tells who is still in the world.
    pub fn sail(&mut self, world: &mut World, flow: &mut Flow, here: impl Fn(u32) -> bool, wind: [f32; 2], dt: f32) {
        let mut i = 0;
        while i < self.bodies.len() {
            let body = &mut self.bodies[i];
            let Some(mut craft) = body.craft.take() else {
                i += 1;
                continue;
            };
            craft.riders.retain(|r| here(r.person));
            if craft.riders.is_empty() {
                let body = self.bodies.swap_remove(i);
                self.park(world, flow, body);
                continue;
            }
            // The ice at the bow holds it fast, or breaks along the hull.
            let half = sqrt(body.parts.len() as f32) * 0.5;
            let way = scale(body.turn.apply(craft.ahead), if craft.wish[0] < 0.0 { -1.0 } else { 1.0 });
            let wide = half.max(1.2) + 0.6;
            let [bow, before] = [half, half + wide + 0.3].map(|far| add(add(body.pivot, body.moved), scale(way, far)));
            craft.ice = world.frozen(bow[0], bow[2]).max(world.frozen(before[0], before[2]));
            let hit = craft.drive(body, world, wind, dt);
            let breaks = craft.ice < crate::world::ice::LOCKS && length(craft.vel) > 0.3;
            if breaks && world.frozen(bow[0], bow[2]) > 0.0 {
                world.ice.open([bow[0], bow[2]], wide);
            }
            body.craft = Some(craft);
            if hit > 4.0 {
                let (pos, id) = (add(body.pivot, body.moved), body.parts[0].1);
                self.impacts.push(Impact { pos, speed: 4.0, id });
            }
            i += 1;
        }
    }

    /// Blocks again. Without room for all of them they fall apart into things.
    fn park(&mut self, world: &mut World, flow: &mut Flow, body: Body) {
        match body.parked(world) {
            Some(cells) => {
                self.moored.berth(&body, cells[0].0);
                for ([x, y, z], id) in cells {
                    world.set_block(x, y, z, id);
                    flow.wake([x, y + 1, z]);
                }
            }
            None => {
                for &(c, id) in &body.parts {
                    self.drop_item(id, body.place(c));
                }
            }
        }
    }
}

impl Body {
    /// Direction in radians, zero as built.
    pub fn yaw(&self) -> f32 {
        let back = self.turn.0[2];
        atan2(-back[0], back[2])
    }

    /// The cells it would take in the world now, `None` without room.
    pub fn parked(&self, world: &World) -> Option<Group> {
        let quarters = floor(self.yaw() / QUARTER + 0.5) & 3;
        let (s, c) = [(0, 1), (1, 0), (0, -1), (-1, 0)][quarters as usize];
        let [px, _, pz] = cell(self.pivot);
        let base = self.moved.map(|v| floor(v + 0.5));
        let near = (0..27).map(|i| [[0, 1, -1][i % 3], [0, 1, 2][i / 9], [0, 1, -1][i / 3 % 3]]);
        near.into_iter().find_map(|off| {
            self.parts
                .iter()
                .map(|&([x, y, z], id)| {
                    let (dx, dz) = (x - px, z - pz);
                    let to = [px + dx * c - dz * s + base[0] + off[0], y + base[1] + off[1], pz + dx * s + dz * c + base[2] + off[2]];
                    world.can_place(to[0], to[1], to[2]).then(|| (to, block::turned(id, quarters as u8)))
                })
                .collect()
        })
    }

    /// Whether any block would be inside of the world.
    pub(super) fn stuck(&self, solid: impl Fn(i32, i32, i32) -> bool, moved: V3, turn: &Turn) -> bool {
        let foot = add(self.pivot, moved);
        self.parts.iter().filter(|(_, id)| block::is_solid(*id)).any(|&(c, _)| {
            let middle = sub(centre(c), self.pivot);
            (0..8).any(|i| {
                let half = |bit: i32, low: f32| if i >> bit & 1 == 0 { -low } else { 0.44 };
                let [x, y, z] = cell(add(foot, turn.apply(add(middle, [half(0, 0.44), half(1, 0.49), half(2, 0.44)]))));
                y < 1 || solid(x, y, z)
            })
        })
    }

    /// Blocks of water it pushes aside.
    fn immersed(&self, world: &World) -> f32 {
        let below = |[x, y, z]: Cell, low: f32| world.water_top(x, y, z).map_or(0.0, |top| (top - low).clamp(0.0, 1.0));
        self.parts.iter().filter(|(_, id)| block::is_solid(*id)).map(|&(c, _)| {
            let low = sub(self.place(c), [0.0, 0.5, 0.0]);
            let [x, y, z] = cell(low);
            let part = (y + 1) as f32 - low[1];
            below([x, y, z], low[1]).min(part) + below([x, y + 1, z], (y + 1) as f32).min(1.0 - part)
        }).sum()
    }
}

impl Craft {
    /// Returns the speed of a hit.
    fn drive(&mut self, body: &mut Body, world: &World, wind: [f32; 2], dt: f32) -> f32 {
        let solid = |x: i32, y: i32, z: i32| world.is_solid(x, y, z);
        let immersed = body.immersed(world);
        let wet = immersed > self.mass * 0.2;
        let rolls = self.wheels >= 2 && self.grounded;
        let ahead = body.turn.apply(self.ahead);
        let speed = dot(self.vel, ahead);
        let [push, side] = self.wish;

        let (top, grip) = match (rolls, wet) {
            (true, _) => (9.0, 2.2),
            (_, true) => (5.5, 0.9),
            // It slides to a halt on dry land, and nothing holds it in the air.
            _ => (0.0, if self.grounded { 6.0 } else { 0.0 }),
        };
        // Whoever steers ahead sets the sails, else they hang loose.
        let level = normalize([ahead[0], 0.0, ahead[2]]);
        let (blown, lean) = if wet && push > 0.0 { self.rig.drive(level, wind, self.mass) } else { (0.0, 0.0) };
        let ice = if wet { (1.0 - self.ice / crate::world::ice::LOCKS).max(0.0) } else { 1.0 };
        let (top, blown) = (top * ice, blown * ice);
        let goal = scale(ahead, if push < 0.0 { push * top * 0.4 } else { (push * top + blown).max(0.0) });
        for axis in [0, 2] {
            self.vel[axis] += (goal[axis] - self.vel[axis]) * (grip * dt).min(1.0);
        }
        let bend = match (rolls, wet) {
            (true, _) => 1.5 * (speed / 3.0).clamp(-1.0, 1.0),
            (_, true) => 0.35 + 0.12 * speed.abs(),
            _ => 0.0,
        };
        self.turning += (side * bend - self.turning) * (5.0 * dt).min(1.0);
        let leans = self.lean + (lean - self.lean) * (1.4 * dt).min(1.0);
        let slope = if wet { slope(world, add(body.pivot, body.moved), heading(self.yaw).apply(self.ahead), body.parts.len()) } else { [0.0; 2] };
        let rock = [0, 1].map(|i| self.rock[i] + (slope[i] - self.rock[i]) * (2.6 * dt).min(1.0));
        let moves = |a: f32, b: f32| (a - b).abs() > 1.0e-5;
        if self.turning.abs() > 0.001 || moves(leans, self.lean) || moves(rock[0], self.rock[0]) || moves(rock[1], self.rock[1]) {
            let yaw = self.yaw + self.turning * dt;
            let right = cross(self.ahead, [0.0, 1.0, 0.0]);
            let turn = leaning(leaning(heading(yaw), right, rock[1]), self.ahead, leans + rock[0]);
            if body.stuck(solid, body.moved, &turn) {
                self.turning = 0.0;
            } else {
                (self.yaw, self.lean, self.rock, body.turn) = (yaw, leans, rock, turn);
            }
        }

        self.vel[1] += GRAVITY * (immersed / self.mass - 1.0).min(1.5) * dt;
        if immersed > 0.0 {
            self.vel[1] *= 1.0 - 3.0 * dt;
        }
        self.vel[1] = self.vel[1].max(-30.0);

        let mut hit = 0.0f32;
        let mut climbs = false;
        for axis in [0, 2] {
            let mut next = body.moved;
            next[axis] += self.vel[axis] * dt;
            if !body.stuck(solid, next, &body.turn) {
                body.moved = next;
                continue;
            }
            // Wheels take one block at a time, look a little ahead for it.
            let mut over = next;
            over[1] += 1.02;
            if rolls && self.vel[axis].abs() > 0.3 && !body.stuck(solid, over, &body.turn) {
                climbs = true;
                continue;
            }
            hit = hit.max(self.vel[axis].abs());
            self.vel[axis] = 0.0;
        }
        let mut next = body.moved;
        if climbs {
            self.vel[1] = 0.0;
            next[1] += CLIMB * dt;
            if !body.stuck(solid, next, &body.turn) {
                body.moved = next;
            }
            return hit;
        }
        next[1] += self.vel[1] * dt;
        self.grounded = false;
        if body.stuck(solid, next, &body.turn) {
            self.grounded = self.vel[1] < 0.0;
            hit = hit.max(self.vel[1].abs() - 4.0);
            self.vel[1] = 0.0;
        } else {
            body.moved = next;
        }
        hit
    }
}

/// Free standing room at a place somebody got off, or above it.
pub fn footing(world: &World, at: V3) -> V3 {
    let free = |p: V3| {
        (0..12).all(|i| {
            let side = |bit: i32| if i >> bit & 1 == 0 { -0.3 } else { 0.3 };
            let [x, y, z] = cell(add(p, [side(0), 0.05 + (i / 4) as f32 * 0.85, side(1)]));
            !world.is_solid(x, y, z)
        })
    };
    let steps = (0..24).map(|i| [at[0], at[1] + i as f32 * 0.25, at[2]]);
    steps.into_iter().find(|p| free(*p)).unwrap_or(at)
}
