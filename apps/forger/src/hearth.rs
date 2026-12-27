//! Campfires: wood burns down in a ring of stones, food turns on the spit.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block::{self, *};
use crate::fire::Air;
use crate::math::*;
use crate::physics::{step, Cell};
use crate::world::World;

/// Seconds one log burns, and until food is done.
pub const LOG: f32 = 75.0;
pub const DONE: f32 = 14.0;

/// What food becomes over a fire.
pub fn roasted(id: block::Id) -> Option<block::Id> {
    match id {
        FISH => Some(GRILLED),
        MEAT => Some(ROAST),
        WHEAT => Some(BREAD),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// Food is done and comes off the spit.
    Done(Cell, block::Id),
    /// The fire has eaten its last log or was put out.
    Out(Cell),
    /// Sparks reach something beside it.
    Catches(Cell),
}

/// A burning campfire as a saved world keeps it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fire {
    pub at: Cell,
    pub left: f32,
    pub food: Option<(block::Id, f32)>,
}

pub struct Hearths {
    left: BTreeMap<Cell, f32>,
    /// Food on the spits and how far it is, 0 to 1.
    pub spits: BTreeMap<Cell, (block::Id, f32)>,
    random: Random,
}

impl Hearths {
    pub fn new(seed: u32) -> Self {
        Self { left: BTreeMap::new(), spits: BTreeMap::new(), random: Random(seed ^ 0xCA3F) }
    }

    pub fn kept(&self) -> Vec<Fire> {
        let cold = self.spits.keys().filter(|c| !self.left.contains_key(*c)).map(|c| (*c, LOG));
        self.left.iter().map(|(c, left)| (*c, *left)).chain(cold).map(|(at, left)| Fire { at, left, food: self.spits.get(&at).copied() }).collect()
    }

    pub fn restore(&mut self, fires: &[Fire]) {
        for f in fires {
            self.left.insert(f.at, f.left);
            self.spits.extend(f.food.map(|food| (f.at, food)));
        }
    }

    /// Use what is in a hand on a campfire. `None` if that does nothing, else
    /// whether it is used up.
    pub fn tend(&mut self, world: &mut World, cell: Cell, hand: block::Id) -> Option<bool> {
        let [x, y, z] = cell;
        let logs = block::logs(world.get_block(x, y, z))?;
        match (logs, hand) {
            (Logs::Fresh, LIGHTER | TORCH) => {
                world.set_block(x, y, z, block::burning(block::LOGS));
                Some(false)
            }
            (Logs::Ashes, WOOD_LOG) => {
                world.set_block(x, y, z, CAMPFIRE);
                Some(true)
            }
            (Logs::Burning(n), WOOD_LOG) if n < block::LOGS => {
                world.set_block(x, y, z, block::burning(n + 1));
                Some(true)
            }
            (Logs::Burning(_), food) if roasted(food).is_some() && !self.spits.contains_key(&cell) => {
                self.spits.insert(cell, (food, 0.0));
                Some(true)
            }
            _ => None,
        }
    }

    /// Water over campfires.
    pub fn douse(&mut self, world: &mut World, middle: V3, reach: f32) {
        let wet: Vec<Cell> = world.hearths.iter().copied().filter(|c| length(sub(c.map(|v| v as f32 + 0.5), middle)) < reach).collect();
        for [x, y, z] in wet {
            self.left.remove(&[x, y, z]);
            world.set_block(x, y, z, ASHES);
        }
    }

    pub fn step(&mut self, world: &mut World, air: Air, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        let cells: Vec<Cell> = world.hearths.iter().copied().collect();
        self.left.retain(|c, _| world.hearths.contains(c));
        for cell in cells {
            let [x, y, z] = cell;
            // Beyond the loaded land time stands still.
            if !world.is_loaded(x, z) {
                continue;
            }
            let Some(Logs::Burning(n)) = block::logs(world.get_block(x, y, z)) else { continue };
            let left = self.left.entry(cell).or_insert(LOG);
            *left -= dt;
            let open = world.top(x, z) <= y;
            let rain = air.fall > 0.3 && open && self.random.unit() < air.fall * dt * 0.05;
            let flooded = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0]].iter().any(|s| {
                let [x, y, z] = step(cell, *s);
                world.get_block(x, y, z) == WATER
            });
            if rain || flooded || (*left <= 0.0 && n == 1) {
                self.left.remove(&cell);
                world.set_block(x, y, z, ASHES);
                signs.push(Sign::Out(cell));
                continue;
            }
            if *left <= 0.0 {
                *left = LOG;
                world.set_block(x, y, z, block::burning(n - 1));
            }
            if let Some((_, done)) = self.spits.get_mut(&cell) {
                *done += dt / DONE;
            }
            // Nothing that burns easily belongs beside or over a fire.
            if self.random.unit() < dt * 1.5 {
                let mut near = |n: u32| (self.random.next() % n) as i32;
                let to = step(cell, [near(3) - 1, near(4), near(3) - 1]);
                let id = world.get_block(to[0], to[1], to[2]);
                if crate::fire::fuel(id).is_some_and(|f| self.random.unit() < f.eager) {
                    signs.push(Sign::Catches(to));
                }
            }
        }
        self.spits.retain(|&cell, &mut (id, done)| {
            let [x, y, z] = cell;
            let there = block::logs(world.get_block(x, y, z)).is_some() || !world.is_loaded(x, z);
            if there && done < 1.0 {
                return true;
            }
            signs.push(Sign::Done(cell, if done < 1.0 { id } else { roasted(id).unwrap_or(id) }));
            false
        });
        signs
    }
}
