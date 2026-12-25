//! Lifts: a platform on a piston. It rises as far as its shaft is free and
//! stops wherever a floor begins beside the shaft. Several lift blocks side
//! by side carry one platform.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use crate::block;
use crate::circuit::{live, AHEAD};
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Blocks a second.
const SPEED: f32 = 3.2;
/// How high a piston reaches, and how many blocks one platform has.
const HIGHEST: i32 = 96;
const WIDEST: usize = 25;
/// Seconds it waits before it comes to somebody.
const PATIENCE: f32 = 0.7;
/// Room for somebody on or below the platform.
const ROOM: i32 = 2;

pub struct Cab {
    /// The blocks it stands on, the first one names it.
    pub cells: Vec<Cell>,
    /// Of the platform above its lowest place.
    pub height: f32,
    pub powered: bool,
    goal: Option<i32>,
    waited: f32,
}

#[derive(Default)]
pub struct Lifts {
    pub cabs: Vec<Cab>,
    /// Heights from a save or a server, by name.
    pub told: BTreeMap<Cell, f32>,
}

impl Cab {
    fn new(cells: Vec<Cell>, height: f32) -> Self {
        Self { cells, height, powered: false, goal: None, waited: 0.0 }
    }

    /// Height of the floor of the platform.
    pub fn floor(&self) -> f32 {
        self.cells[0][1] as f32 + 1.0 + self.height
    }

    /// Whether somebody is within the shaft, seen from above.
    pub fn below(&self, pos: V3, more: f32) -> bool {
        let inside = |at: f32, c: i32| at > c as f32 - more && at < c as f32 + 1.0 + more;
        self.cells.iter().any(|c| inside(pos[0], c[0]) && inside(pos[2], c[2]))
    }

    pub fn carries(&self, pos: V3) -> bool {
        self.below(pos, 0.2) && (pos[1] - self.floor()).abs() < 0.4
    }

    /// The highest place of the platform.
    fn top(&self, world: &World) -> i32 {
        let free = |n: i32| self.cells.iter().all(|&[x, y, z]| !world.is_solid(x, y + n, z) && y + n < 255);
        ((1..=HIGHEST + ROOM).take_while(|&n| free(n)).count() as i32 - ROOM).max(0)
    }

    /// Heights with a floor to step onto.
    pub fn stops(&self, world: &World) -> Vec<i32> {
        let beside: BTreeSet<Cell> = self.cells.iter().flat_map(|&c| AHEAD.map(|s| step(c, s))).filter(|c| !self.cells.contains(c)).collect();
        let door = |h: i32| beside.iter().any(|&[x, y, z]| world.is_solid(x, y + h, z) && (1..=ROOM).all(|n| !world.is_solid(x, y + h + n, z)));
        (0..=self.top(world)).filter(|&h| h == 0 || door(h)).collect()
    }

    /// Go to the next stop above or below.
    fn send(&mut self, world: &World, up: bool) -> bool {
        let stops = self.stops(world);
        let next = if up {
            stops.into_iter().find(|&h| h as f32 > self.height + 0.1)
        } else {
            stops.into_iter().rev().find(|&h| (h as f32) < self.height - 0.1)
        };
        self.goal = next.or(self.goal);
        next.is_some()
    }

    fn step(&mut self, world: &World, people: &[V3], others: &[V3], dt: f32) {
        // Without power the brake holds.
        if !self.powered || !self.cells.iter().all(|c| world.is_loaded(c[0], c[2])) {
            return;
        }
        let Some(goal) = self.goal else { return self.wait(world, people, dt) };
        let goal = (goal as f32).min(self.top(world) as f32);
        let way = goal - self.height;
        if way.abs() < 0.02 {
            (self.height, self.goal, self.waited) = (goal, None, 0.0);
            return;
        }
        let floor = self.floor();
        // Nobody gets crushed.
        let under = |p: &V3| self.below(*p, 0.25) && p[1] < floor - 0.5 && p[1] + 2.1 > floor;
        if way < 0.0 && people.iter().chain(others).any(under) {
            return;
        }
        let speed = (0.4 + way.abs() * 2.5).min(SPEED);
        self.height += (speed * dt).min(way.abs()) * if way > 0.0 { 1.0 } else { -1.0 };
    }

    /// It comes when somebody stands beside the shaft and nobody uses it.
    fn wait(&mut self, world: &World, people: &[V3], dt: f32) {
        let used = people.iter().any(|p| self.carries(*p));
        let base = self.cells[0][1] as f32 + 1.0;
        let caller = people.iter().find(|p| self.below(**p, 1.6) && !self.below(**p, 0.0) && (p[1] - self.floor()).abs() > 0.6);
        let Some(p) = caller.filter(|_| !used) else {
            self.waited = 0.0;
            return;
        };
        self.waited += dt;
        if self.waited > PATIENCE {
            self.goal = self.stops(world).into_iter().find(|&h| (p[1] - base - h as f32).abs() < 0.6);
            self.waited = 0.0;
        }
    }
}

impl Lifts {
    /// Join the blocks to platforms and see which have power.
    pub fn look(&mut self, world: &World, blocks: Vec<Cell>) {
        let mut left: BTreeSet<Cell> = blocks.into_iter().collect();
        let mut old = core::mem::take(&mut self.cabs);
        while let Some(first) = left.pop_first() {
            let mut cells = alloc::vec![first];
            let mut i = 0;
            while i < cells.len() {
                for side in AHEAD {
                    let next = step(cells[i], side);
                    if cells.len() < WIDEST && left.remove(&next) {
                        cells.push(next);
                    }
                }
                i += 1;
            }
            let known = old.iter().position(|c| c.cells == cells).map(|at| old.swap_remove(at));
            let mut cab = known.unwrap_or_else(|| {
                let height = self.told.get(&first).copied().unwrap_or(0.0);
                Cab::new(cells, height)
            });
            cab.powered = cab.cells.iter().any(|&c| SIDES.iter().any(|s| live(world, step(c, *s), c)));
            self.cabs.push(cab);
        }
    }

    pub fn step(&mut self, world: &World, people: &[V3], others: &[V3], dt: f32) {
        self.cabs.iter_mut().for_each(|c| c.step(world, people, others, dt));
    }

    /// A guest only follows what the server tells.
    pub fn follow(&mut self, k: f32) {
        for cab in &mut self.cabs {
            if let Some(goal) = self.told.get(&cab.cells[0]) {
                cab.height += (goal - cab.height) * k;
            }
        }
    }

    pub fn heights(&self) -> Vec<(Cell, f32)> {
        self.cabs.iter().map(|c| (c.cells[0], c.height)).collect()
    }

    /// The floor of the platform that carries somebody at `pos`.
    pub fn floor(&self, pos: V3) -> Option<f32> {
        self.cabs.iter().find(|c| c.height > 0.0 && c.carries(pos)).map(|c| c.floor())
    }

    /// The platform somebody stands on.
    pub fn under(&self, pos: V3) -> Option<&Cab> {
        self.cabs.iter().find(|c| c.carries(pos))
    }

    /// Somebody on a platform wants to go up or down.
    pub fn ride(&mut self, world: &World, pos: V3, up: bool) -> bool {
        self.cabs.iter_mut().find(|c| c.carries(pos)).is_some_and(|c| c.powered && c.send(world, up))
    }

    /// Call a platform down to the block it stands on.
    pub fn call(&mut self, at: Cell) -> bool {
        let cab = self.cabs.iter_mut().find(|c| c.powered && c.cells.contains(&at));
        cab.map(|c| c.goal = Some(0)).is_some()
    }
}
