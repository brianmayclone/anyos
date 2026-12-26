//! Water that climbs without power: a ram beside a river uses the push of
//! much water to lift a little of it, pipes lead it on, and a fountain gives
//! it out. Everything follows from the blocks.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use crate::block::{self, PIPE, RAM, TAP};
use crate::circuit::at;
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Blocks one ram lifts the water. More of them on the same pipes add up.
pub const LIFT: i32 = 20;
/// Slower water does not move the valve.
const LEAST: f32 = 0.25;
/// Pipes looked at from one ram.
const LONGEST: usize = 1500;
/// Seconds between two looks. Water takes its time.
const BEAT: f32 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Works,
    /// No water at the ram.
    Dry,
    /// The water beside it does not flow.
    Still,
}

pub fn ram(world: &World, c: Cell) -> State {
    let wet = SIDES.iter().map(|s| step(c, *s)).find(|c| world.get_block(c[0], c[1], c[2]) == block::WATER);
    match wet {
        None => State::Dry,
        Some([x, _, z]) if length(world.current(x, z)) < LEAST => State::Still,
        _ => State::Works,
    }
}

/// Why a fountain gives water or not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tap {
    Flows,
    /// No ram that works is joined to it.
    Alone,
    /// So many blocks are missing.
    TooHigh(i32),
}

#[derive(Default)]
pub struct Pipes {
    wait: f32,
    pub taps: BTreeMap<Cell, Tap>,
    /// Rams that worked when somebody was last near.
    working: BTreeSet<Cell>,
}

impl Pipes {
    /// Look where water arrives. `parts` are the rams and fountains.
    pub fn look(&mut self, world: &World, rams: Vec<Cell>, taps: Vec<Cell>, dt: f32) {
        self.wait -= dt;
        if self.wait > 0.0 && taps.len() == self.taps.len() {
            return;
        }
        self.wait = BEAT;
        self.working.retain(|c| rams.contains(c));
        for &c in rams.iter().filter(|c| super::wheel::known(world, **c)) {
            if ram(world, c) == State::Works { self.working.insert(c) } else { self.working.remove(&c) };
        }
        self.taps = taps.into_iter().map(|c| (c, Tap::Alone)).collect();
        let mut seen: BTreeSet<Cell> = BTreeSet::new();
        for &start in &self.working {
            if seen.contains(&start) {
                continue;
            }
            // Everything on these pipes.
            let mut cells = alloc::vec![start];
            seen.insert(start);
            let mut i = 0;
            while i < cells.len() && i < LONGEST {
                for s in SIDES {
                    let next = step(cells[i], s);
                    if matches!(at(world, next), PIPE | RAM | TAP) && seen.insert(next) {
                        cells.push(next);
                    }
                }
                i += 1;
            }
            let pushing: Vec<Cell> = cells.iter().copied().filter(|c| self.working.contains(c)).collect();
            let low = pushing.iter().map(|c| c[1]).min().unwrap_or(start[1]);
            let reach = low + pushing.len() as i32 * LIFT;
            for c in cells {
                if let Some(t) = self.taps.get_mut(&c) {
                    *t = if c[1] <= reach { Tap::Flows } else { Tap::TooHigh(c[1] - reach) };
                }
            }
        }
    }

    pub fn flowing(&self) -> impl Iterator<Item = Cell> + '_ {
        self.taps.iter().filter(|t| *t.1 == Tap::Flows).map(|t| *t.0)
    }
}

/// Whether a pipe leads on to this neighbour.
pub fn joins(world: &World, c: Cell) -> bool {
    matches!(at(world, c), PIPE | RAM | TAP)
}
