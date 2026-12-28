//! Ships nobody is aboard of. For all rules they are blocks of the world, so
//! they can be built on, saved and boarded. What is seen of them rides the
//! waves like a craft under way, as long as nothing holds them fast.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::bodies::Body;
use super::craft::{afloat, buoyancy, gather, heading, leaning, slope};
use super::structure::Group;
use super::{centre, step, Cell, SIDES};
use crate::block;
use crate::math::*;
use crate::world::{World, SEA_LEVEL};

const AHEAD: V3 = [0.0, 0.0, -1.0];
const RIGHT: V3 = [1.0, 0.0, 0.0];
const QUARTER: f32 = core::f32::consts::FRAC_PI_2;

pub struct Moored {
    /// As it is seen now. Its parts are where the blocks of the world are.
    pub body: Body,
    pose: Pose,
    /// How much higher than its blocks it lies in level water.
    floats: f32,
}

#[derive(Clone, Copy, Default)]
struct Pose {
    /// How far it still is from its berth.
    off: V3,
    yaw: f32,
    lift: f32,
    rock: [f32; 2],
}

impl Pose {
    fn turn(&self) -> Turn {
        leaning(leaning(heading(self.yaw), RIGHT, self.rock[1]), AHEAD, self.rock[0])
    }

    fn moved(&self) -> V3 {
        add(self.off, [0.0, self.lift, 0.0])
    }
}

/// Where a craft was at the moment it became blocks.
struct Berth {
    helm: Cell,
    at: V3,
    yaw: f32,
}

#[derive(Default)]
pub struct Moorings {
    pub ships: Vec<Moored>,
    berths: Vec<Berth>,
    /// Until the helms are looked at again, for land that was loaded.
    wait: f32,
}

/// The ship around a helm and how high it floats, if the waves can move it.
fn floating(world: &World, helm: Cell) -> Option<(Group, f32)> {
    let parts = gather(world, helm).ok()?;
    let own: BTreeSet<Cell> = parts.iter().map(|(c, _)| *c).collect();
    // A load on deck would stay behind. The shore and piers only stand in its way.
    let loaded = || {
        own.iter().map(|&c| step(c, [0, 1, 0])).any(|c| {
            let id = world.get_block(c[0], c[1], c[2]);
            !matches!(id, block::AIR | block::WATER | block::LAVA) && !own.contains(&c)
        })
    };
    let floats = buoyancy(&parts)?;
    (afloat(world, &parts) && !loaded()).then_some((parts, floats))
}

/// What is in the cells of a ship while it is seen elsewhere: water or air.
fn below(world: &World, parts: &Group) -> BTreeMap<Cell, block::Id> {
    let mut cells: BTreeMap<Cell, block::Id> = parts.iter().map(|(c, _)| (*c, block::AIR)).collect();
    let mut wet: Vec<Cell> = Vec::new();
    let low = || parts.iter().map(|p| p.0).filter(|c| c[1] <= SEA_LEVEL);
    wet.extend(low().filter(|&c| SIDES[1..].iter().map(|&side| step(c, side)).any(|[x, y, z]| world.get_block(x, y, z) == block::WATER)));
    while let Some(c) = wet.pop() {
        if cells.insert(c, block::WATER) != Some(block::WATER) {
            wet.extend(SIDES.iter().map(|&side| step(c, side)).filter(|n| n[1] <= SEA_LEVEL && cells.get(n) == Some(&block::AIR)));
        }
    }
    cells
}

impl Moorings {
    /// A craft becomes blocks, its helm the one in this cell.
    pub(super) fn berth(&mut self, body: &Body, helm: Cell) {
        let yaw = body.yaw();
        let yaw = yaw - floor(yaw / QUARTER + 0.5) as f32 * QUARTER;
        self.berths.push(Berth { helm, at: body.place(body.parts[0].0), yaw });
        self.wait = 0.0;
    }

    /// How far the ship around a helm is from its blocks.
    pub(super) fn lies(&self, helm: Cell) -> Option<V3> {
        let ship = self.ships.iter().find(|s| s.body.parts.iter().any(|p| p.0 == helm))?;
        Some(sub(ship.body.place(helm), centre(helm)))
    }

    /// The ship somebody stands on, or jumps on.
    pub fn below(&self, feet: V3) -> Option<&Body> {
        let [x, y, z] = cell(sub(feet, [0.0, 0.1, 0.0]));
        self.ships.iter().map(|s| &s.body).find(|b| b.parts.iter().any(|(c, _)| c[0] == x && c[2] == z && (0..3).contains(&(y - c[1]))))
    }

    /// An eye and its view as if the ship it looks at lay still. Blocks are
    /// built and broken there.
    pub fn still(&self, eye: V3, ray: V3, reach: f32) -> (V3, V3) {
        for i in 1..=(reach * 8.0) as i32 {
            let p = add(eye, scale(ray, i as f32 / 8.0));
            for body in self.ships.iter().map(|s| &s.body) {
                let back = |v: V3| body.turn.0.map(|axis| dot(axis, v));
                let home = |p: V3| add(body.pivot, back(sub(p, add(body.pivot, body.moved))));
                let c = cell(home(p));
                if body.parts.iter().any(|part| part.0 == c) {
                    return (home(eye), back(ray));
                }
            }
        }
        (eye, ray)
    }

    /// Look for ships and let them ride the waves.
    pub fn step(&mut self, world: &mut World, dt: f32) {
        self.wait -= dt;
        if self.wait <= 0.0 || core::mem::take(&mut world.hulls) {
            self.wait = 1.0;
            world.hulls = false;
            self.look(world);
        }
        for ship in &mut self.ships {
            ship.ride(world, dt);
        }
    }

    fn look(&mut self, world: &mut World) {
        let mut before = core::mem::take(&mut self.ships);
        let mut new = Vec::new();
        let mut cells = BTreeMap::new();
        // Where water is drawn level, or is a mirror, blocks may stay blocks.
        let helms: Vec<Cell> = if world.sea.fine && world.sea.force > 0.0 { world.helms.iter().copied().collect() } else { Vec::new() };
        for helm in helms {
            if cells.contains_key(&helm) || world.get_block(helm[0], helm[1], helm[2]) != block::HELM {
                continue;
            }
            let Some((parts, floats)) = floating(world, helm) else { continue };
            cells.extend(below(world, &parts));
            let sum = parts.iter().fold([0; 3], |s: Cell, (c, _)| [s[0] + c[0], s[1], s[2] + c[2]]);
            let n = parts.len() as i32;
            let pivot = [sum[0].div_euclid(n) as f32 + 0.5, helm[1] as f32, sum[2].div_euclid(n) as f32 + 0.5];
            let was = before.iter().position(|s| s.body.parts[0].0 == helm).map(|i| before.swap_remove(i));
            let berth = self.berths.iter().find(|b| parts.iter().any(|p| p.0 == b.helm));
            let pose = match (&was, berth) {
                (Some(was), _) => Some(was.pose),
                (_, Some(b)) => {
                    let from = add(b.at, heading(b.yaw).apply(sub(pivot, centre(b.helm))));
                    Some(Pose { off: sub(from, pivot), yaw: b.yaw, ..Pose::default() })
                }
                _ => None,
            };
            self.ships.push(Moored { body: Body::shown(0, pivot, None, parts), pose: pose.unwrap_or_default(), floats });
            new.push(was.is_none());
        }
        self.berths.clear();
        world.moor(cells);
        for (ship, new) in self.ships.iter_mut().zip(new) {
            ship.settle(world, new);
        }
    }
}

impl Moored {
    fn swell(&self, world: &World) -> (f32, [f32; 2]) {
        let at = self.body.pivot;
        (self.floats + world.rise + world.swell(at[0], at[2]), slope(world, at, AHEAD, self.body.parts.len()))
    }

    fn fits(&self, world: &World, pose: &Pose) -> bool {
        !self.body.stuck(|x, y, z| block::is_solid(world.seen(x, y, z)), pose.moved(), &pose.turn())
    }

    fn show(&mut self, pose: Pose) {
        (self.body.moved, self.body.turn, self.pose) = (pose.moved(), pose.turn(), pose);
    }

    /// A new one is on the waves at once.
    fn settle(&mut self, world: &World, new: bool) {
        let mut pose = self.pose;
        if new {
            let (lift, rock) = self.swell(world);
            // Where a craft was, it lay on the waves already.
            pose.off[1] = if pose.off == [0.0; 3] { 0.0 } else { pose.off[1] - lift };
            (pose.lift, pose.rock) = (lift, rock);
        }
        self.show(if self.fits(world, &pose) { pose } else { Pose::default() });
    }

    fn ride(&mut self, world: &World, dt: f32) {
        let (lift, rock) = self.swell(world);
        let mut pose = self.pose;
        let home = 1.0 - (0.8 * dt).min(1.0);
        pose.off = scale(pose.off, home);
        pose.yaw *= home;
        pose.lift += (lift - pose.lift) * (6.0 * dt).min(1.0);
        (0..2).for_each(|i| pose.rock[i] += (rock[i] - pose.rock[i]) * (3.0 * dt).min(1.0));
        // Aground or beside a pier it moves as far as there is room.
        let (rock, lift) = (self.pose.rock, self.pose.lift);
        let less = [pose, Pose { rock, ..pose }, Pose { lift, ..pose }];
        if let Some(pose) = less.into_iter().find(|p| self.fits(world, p)) {
            self.show(pose);
        }
    }
}
