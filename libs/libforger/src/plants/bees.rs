//! Bees: colonies in wild nests and in hives. They fill their combs where
//! flowers grow nearby, help wheat along, rest in rain, night and winter, and
//! defend what they have, unless smoke keeps them calm. How many combs are
//! full is a part of the block, so nothing else has to be kept.

use alloc::vec::Vec;

use super::Climate;
use crate::block::{self, COMBS};
use crate::land::flora;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// How far they fly to flowers, and to wheat.
pub const FLIES: i32 = 8;
pub const VISITS: i32 = 10;
/// So many flowers are plenty.
pub const PLENTY: usize = 12;
/// How much faster wheat grows with them.
pub const HELPS: f32 = 1.25;
/// Seconds between two looks at all homes, and for one comb with plenty of
/// flowers in the best time.
const BEAT: f32 = 5.0;
const FILLS: f32 = 110.0;
/// Seconds until a colony with full combs divides, if there is a free hive.
const DIVIDES: f32 = 150.0;
/// How far a new colony moves.
const MOVES: i32 = 14;
/// Full combs that go with a swarm somebody catches.
pub const TAKES: u8 = 2;
/// Seconds they stay angry, how far they follow, and seconds between stings.
const RAGES: f32 = 7.0;
const FOLLOWS: f32 = 7.0;
const STINGS: f32 = 1.3;
/// How far a campfire keeps them calm.
const SMOKE: i32 = 5;
/// Wild nests are at least so far from any other home.
const ALONE: i32 = 44;

pub struct Bees {
    wait: f32,
    random: Random,
    /// Homes that somebody has disturbed, and for how long yet.
    pub angry: Vec<(Cell, f32)>,
    sting: f32,
}

/// Flowers in reach of a home, at most `PLENTY`.
pub fn flowers(world: &World, [x, y, z]: Cell) -> Vec<Cell> {
    let mut out = Vec::new();
    for (dx, dz) in (-FLIES..=FLIES).flat_map(|dx| (-FLIES..=FLIES).map(move |dz| (dx, dz))) {
        let up = (-5..=3).find(|up| block::is_flower(world.get_block(x + dx, y + up, z + dz)));
        out.extend(up.map(|up| [x + dx, y + up, z + dz]));
        if out.len() == PLENTY {
            break;
        }
    }
    out
}

/// Homes of bees around a cell, with or without somebody in it.
fn homes(world: &World, [x, _, z]: Cell, far: i32) -> impl Iterator<Item = Cell> + '_ {
    let all = world.hives.range([x - far, i32::MIN, i32::MIN]..=[x + far, i32::MAX, i32::MAX]);
    all.filter(move |c| (c[2] - z).abs() <= far).copied()
}

fn combs(world: &World, [x, y, z]: Cell) -> Option<u8> {
    block::combs(world.get_block(x, y, z))
}

/// Whether bees come to a plant.
pub fn visited(world: &World, at: Cell) -> bool {
    homes(world, at, VISITS).any(|c| (c[1] - at[1]).abs() <= VISITS && combs(world, c).is_some())
}

/// Whether smoke of a campfire reaches a home.
pub fn calm(world: &World, at: Cell) -> bool {
    world.hearths.iter().any(|c| (c[0] - at[0]).abs() <= SMOKE && (c[2] - at[2]).abs() <= SMOKE && (-1..=SMOKE).contains(&(at[1] - c[1])))
}

/// Whether they fly at all.
pub fn awake(climate: Climate, dark: bool) -> bool {
    !dark && climate.rain < 0.2 && climate.warmth() > 0.3
}

impl Bees {
    pub fn new(seed: u32) -> Self {
        Self { wait: BEAT, random: Random(seed ^ 0xBEE5), angry: Vec::new(), sting: 0.0 }
    }

    fn set(world: &mut World, at: Cell, combs: u8) {
        let [x, y, z] = at;
        let id = world.get_block(x, y, z);
        world.set_block(x, y, z, block::with_combs(id, combs));
    }

    /// Time passes for all homes whose land is there. `near` are places of
    /// people, wild nests appear around them.
    pub fn step(&mut self, world: &mut World, climate: Climate, dark: bool, near: &[V3], dt: f32) {
        self.angry.iter_mut().for_each(|a| a.1 -= dt);
        self.angry.retain(|a| a.1 > 0.0);
        self.wait -= dt;
        if self.wait > 0.0 {
            return;
        }
        self.wait += BEAT;
        if !awake(climate, dark) {
            return;
        }
        let all: Vec<Cell> = world.hives.iter().filter(|c| world.is_loaded(c[0], c[2])).copied().collect();
        for at in all {
            let Some(full) = combs(world, at) else { continue };
            if full < COMBS {
                let food = flowers(world, at).len() as f32 / PLENTY as f32;
                if self.random.unit() < BEAT / FILLS * climate.warmth() * food {
                    Self::set(world, at, full + 1);
                }
            } else if climate.season < 2.0 && self.random.unit() < BEAT / DIVIDES {
                self.divide(world, at);
            }
        }
        for &pos in near {
            if self.random.unit() < 0.05 * climate.warmth() {
                self.nest(world, pos);
            }
        }
    }

    /// Half of a strong colony moves into a free hive nearby.
    fn divide(&mut self, world: &mut World, at: Cell) {
        let free = homes(world, at, MOVES).filter(|c| world.is_loaded(c[0], c[2]) && world.get_block(c[0], c[1], c[2]) == block::HIVE);
        let gap = |c: &Cell| (0..3).map(|k| (c[k] - at[k]).pow(2)).sum::<i32>();
        let Some(to) = free.min_by_key(gap) else { return };
        Self::set(world, to, 0);
        Self::set(world, at, COMBS - TAKES);
    }

    /// Wild bees look for an oak with flowers around it.
    fn nest(&mut self, world: &mut World, pos: V3) {
        for _ in 0..30 {
            let [x, _, z] = cell(add(pos, [self.random.around(28.0), 0.0, self.random.around(28.0)]));
            let y = world.height(x, z) + 1;
            if !world.is_loaded(x, z) || world.get_block(x, y, z) != block::WOOD_LOG || homes(world, [x, y, z], ALONE).next().is_some() {
                continue;
            }
            // The whole tree and its surroundings have to be there.
            if ![(-9, -9), (9, -9), (-9, 9), (9, 9)].iter().all(|(dx, dz)| world.is_loaded(x + dx, z + dz)) {
                continue;
            }
            let turn = self.random.next();
            let Some(at) = flora::perch(&|[x, y, z]| world.get_block(x, y, z), [x, y, z], turn) else { continue };
            if flowers(world, at).len() >= 3 {
                world.set_block(at[0], at[1], at[2], block::NEST);
                return;
            }
        }
    }

    /// Somebody takes the honey. How many combs it was.
    pub fn harvest(&mut self, world: &mut World, at: Cell) -> Option<u8> {
        let full = combs(world, at).filter(|n| *n > 0)?;
        Self::set(world, at, 0);
        self.rouse(world, at);
        Some(full)
    }

    /// Somebody catches a swarm with a net. Weak colonies stay together.
    pub fn catch(&mut self, world: &mut World, at: Cell) -> bool {
        let Some(full) = combs(world, at) else { return false };
        self.rouse(world, at);
        if full < TAKES {
            return false;
        }
        Self::set(world, at, full - TAKES);
        true
    }

    /// A swarm gets a hive of its own.
    pub fn settle(world: &mut World, at: Cell) -> bool {
        let free = world.get_block(at[0], at[1], at[2]) == block::HIVE;
        if free {
            Self::set(world, at, 0);
        }
        free
    }

    /// They come out, unless there is smoke.
    pub fn rouse(&mut self, world: &World, at: Cell) {
        if !calm(world, at) {
            self.angry.retain(|a| a.0 != at);
            self.angry.push((at, RAGES));
        }
    }

    /// Who is stung now, and by bees from where. Water keeps them off.
    pub fn stings(&mut self, world: &World, people: &[(u32, V3)], dt: f32) -> Vec<(u32, V3)> {
        self.sting -= dt;
        if self.angry.is_empty() || self.sting > 0.0 {
            return Vec::new();
        }
        self.sting = STINGS;
        let home = |c: &Cell| c.map(|v| v as f32 + 0.5);
        let wet = |p: V3| {
            let [x, y, z] = cell(add(p, [0.0, 1.2, 0.0]));
            world.get_block(x, y, z) == block::WATER
        };
        let hunted = |p: V3| self.angry.iter().map(|a| home(&a.0)).find(|h| length(sub(p, *h)) < FOLLOWS);
        people.iter().filter(|p| !wet(p.1)).filter_map(|p| Some((p.0, hunted(p.1)?))).collect()
    }
}
