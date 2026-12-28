//! Lava creeps where water runs. It goes down first, sideways only a few
//! blocks, sets fire to what burns and turns to stone: slowly in the air, at
//! once in water. What the land was made with stays hot for good.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use super::{step, Cell, SIDES};
use crate::block::{self, AIR, BASALT, LAVA, OBSIDIAN, WATER};
use crate::land::volcano::{Volcano, FOOT};
use crate::math::Random;
use crate::world::World;

/// Cells of flowing lava at the same time.
pub const MOST: usize = 620;
/// Seconds between two looks, cells that fill in each and cells looked at.
const BEAT: f32 = 0.2;
const FILLS: usize = 4;
const LOOKS: usize = 96;
/// Blocks it creeps over level ground.
pub const REACH: u8 = 4;
/// Seconds until flowing lava is stone, at least and at most.
const COOLS: [f32; 2] = [28.0, 70.0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// It met water here.
    Hisses(Cell),
    /// This has become so hot that it may catch fire.
    Kindles(Cell),
}

#[derive(Clone, Copy, Debug)]
struct Hot {
    /// Seconds until it is stone, and blocks it may still creep.
    left: f32,
    reach: u8,
}

pub struct Lava {
    flowing: BTreeMap<Cell, Hot>,
    front: VecDeque<Cell>,
    random: Random,
    wait: f32,
}

fn at(world: &World, [x, y, z]: Cell) -> block::Id {
    world.get_block(x, y, z)
}

/// Whether somebody or something put this into the cell after the land was made.
fn later(world: &World, [x, y, z]: Cell) -> bool {
    world.modifications.contains_key(&(x, y, z))
}

/// Lava in a crater belongs to the volcano, it neither cools nor runs dry.
fn crater(world: &World, cell: Cell) -> bool {
    world.lines.volcano(cell[0], cell[2]).is_some_and(|v| v.holds(cell))
}

/// What gives way to it.
fn yields(id: block::Id) -> bool {
    id == AIR || block::is_slim(id) || block::is_leaves(id) || id == block::SNOW
}

impl Lava {
    pub fn new(seed: u32) -> Self {
        Self { flowing: BTreeMap::new(), front: VecDeque::new(), random: Random(seed ^ 0x1A7A), wait: 0.0 }
    }

    /// Cells that will be stone some day.
    pub fn flowing(&self) -> usize {
        self.flowing.len()
    }

    /// Take over what still flowed when the world was saved.
    pub fn recall(&mut self, world: &World) {
        let old = world.modifications.iter().filter(|(_, id)| **id == LAVA).map(|(&(x, y, z), _)| [x, y, z]);
        for cell in old.filter(|c| !crater(world, *c)).take(MOST * 4) {
            let left = self.cooling();
            self.flowing.insert(cell, Hot { left, reach: 0 });
        }
    }

    /// Whether lava may enter a cell. During an eruption it melts its way
    /// through the stone of the one before.
    fn free(&self, world: &World, cell: Cell, fed: &[Volcano]) -> bool {
        let id = at(world, cell);
        if !(1..250).contains(&cell[1]) || !world.is_loaded(cell[0], cell[2]) {
            return false;
        }
        yields(id) || id == BASALT && later(world, cell) && over(cell, fed)
    }

    fn cooling(&mut self) -> f32 {
        COOLS[0] + self.random.unit() * (COOLS[1] - COOLS[0])
    }

    /// `rain` cools what lies open. Lava on the slopes of the volcanoes in
    /// `fed` stays hot, it gets new one from above.
    pub fn step(&mut self, world: &mut World, fed: &[Volcano], rain: f32, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        for cell in core::mem::take(&mut world.stirred) {
            if self.front.len() < MOST * 8 {
                self.front.push_back(cell);
            }
        }
        self.wait -= dt;
        if self.wait > 0.0 || self.front.is_empty() && self.flowing.is_empty() {
            return signs;
        }
        self.wait = BEAT;
        self.creep(world, fed, &mut signs);
        self.cool(world, fed, rain, &mut signs);
        signs
    }

    /// Fill the next cells, the oldest first.
    fn creep(&mut self, world: &mut World, fed: &[Volcano], signs: &mut Vec<Sign>) {
        let mut filled = 0;
        for _ in 0..self.front.len().min(LOOKS) {
            let Some(cell) = self.front.pop_front() else { break };
            // Around a cell that changed as well as in it.
            if !world.is_loaded(cell[0], cell[2]) {
                continue;
            }
            if at(world, cell) != LAVA {
                self.flowing.remove(&cell);
                let near = SIDES.iter().map(|s| step(cell, *s)).filter(|c| at(world, *c) == LAVA);
                near.for_each(|c| self.front.push_back(c));
                continue;
            }
            if self.quench(world, cell, signs) {
                continue;
            }
            let natural = !later(world, cell) || crater(world, cell);
            if !natural && !self.flowing.contains_key(&cell) {
                // From a saved world, or it fell from the sky.
                let left = self.cooling();
                self.flowing.insert(cell, Hot { left, reach: 0 });
            }
            for side in SIDES {
                let next = step(cell, side);
                if !matches!(at(world, next), AIR | LAVA | WATER | BASALT | block::STONE) {
                    signs.push(Sign::Kindles(next));
                }
            }
            // It waits for the land beside it, else it would leave its way.
            let falls = self.free(world, step(cell, SIDES[0]), fed);
            if !falls && SIDES[2..].iter().any(|s| !world.is_loaded(cell[0] + s[0], cell[2] + s[2])) {
                self.front.push_back(cell);
                continue;
            }
            let reach = if natural { REACH } else { self.flowing.get(&cell).map_or(0, |h| h.reach) };
            let ways = self.ways(world, cell, natural, reach, fed);
            if ways.is_empty() {
                continue;
            }
            if self.flowing.len() >= MOST {
                // It has to wait for some to cool.
                self.front.push_back(cell);
                break;
            }
            // A stream is as old as where it comes from, else it would never end.
            let old = self.flowing.get(&cell).filter(|_| !natural).map(|h| h.left);
            for (to, reach) in ways {
                let left = self.cooling().min(old.unwrap_or(COOLS[1]));
                self.flowing.insert(to, Hot { left, reach });
                world.set_block(to[0], to[1], to[2], LAVA);
                filled += 1;
            }
            if filled >= FILLS {
                break;
            }
        }
    }

    /// Where it goes from here, and how far beyond.
    fn ways(&mut self, world: &World, cell: Cell, natural: bool, reach: u8, fed: &[Volcano]) -> Vec<(Cell, u8)> {
        let below = step(cell, SIDES[0]);
        if self.free(world, below, fed) {
            return alloc::vec![(below, REACH)];
        }
        if reach == 0 || !natural && at(world, below) == LAVA {
            return Vec::new();
        }
        let sides: Vec<Cell> = SIDES[2..].iter().map(|s| step(cell, *s)).filter(|c| self.free(world, *c, fed)).collect();
        let drops: Vec<Cell> = sides.iter().copied().filter(|c| self.free(world, step(*c, SIDES[0]), fed)).collect();
        if drops.is_empty() {
            return sides.into_iter().map(|c| (c, reach - 1)).collect();
        }
        // One stream, not a carpet.
        let one = drops[self.random.next() as usize % drops.len()];
        alloc::vec![(one, REACH)]
    }

    /// Water beside lava: both change.
    fn quench(&mut self, world: &mut World, cell: Cell, signs: &mut Vec<Sign>) -> bool {
        if !SIDES.iter().any(|s| at(world, step(cell, *s)) == WATER) {
            return false;
        }
        self.harden(world, cell);
        signs.push(Sign::Hisses(cell));
        true
    }

    /// Stone from lava: black glass from a lake, basalt from a stream.
    pub fn harden(&mut self, world: &mut World, cell: Cell) {
        let [x, y, z] = cell;
        let now = if world.is_loaded(x, z) { at(world, cell) } else { world.modifications.get(&(x, y, z)).copied().unwrap_or(AIR) };
        if now == LAVA {
            let lake = !later(world, cell);
            self.flowing.remove(&cell);
            world.set_block(x, y, z, if lake { OBSIDIAN } else { BASALT });
        }
    }

    fn cool(&mut self, world: &mut World, fed: &[Volcano], rain: f32, signs: &mut Vec<Sign>) {
        let mut done = Vec::new();
        for (&cell, hot) in &mut self.flowing {
            // Land nobody is near has only its list of changes.
            let known = world.is_loaded(cell[0], cell[2]);
            if known && at(world, cell) != LAVA {
                done.push(cell);
            } else if !over(cell, fed) {
                let open = known && rain > 0.05 && world.top(cell[0], cell[2]) <= cell[1];
                hot.left -= BEAT * if open { 1.0 + rain * 2.0 } else { 1.0 };
                if hot.left <= 0.0 {
                    done.push(cell);
                }
            }
        }
        for cell in done {
            self.harden(world, cell);
            self.flowing.remove(&cell);
        }
        // Now and then a stream finds another way, or something to burn.
        for _ in 0..2 {
            let n = self.flowing.len();
            if n == 0 {
                return;
            }
            let Some((&cell, _)) = self.flowing.iter().nth(self.random.next() as usize % n) else { return };
            if self.front.len() < MOST {
                self.front.push_back(cell);
            }
            let mut near = || (self.random.next() % 3) as i32 - 1;
            signs.push(Sign::Kindles(step(cell, [near(), near() + 1, near()])));
        }
    }

    /// Water poured on a place. Returns how many cells became stone.
    pub fn douse(&mut self, world: &mut World, to: Cell) -> usize {
        let around = (-1..=1).flat_map(|y| (-1..=1).flat_map(move |x| (-1..=1).map(move |z| step(to, [x, y, z]))));
        let hot: Vec<Cell> = around.filter(|c| at(world, *c) == LAVA && !block::is_solid(at(world, step(*c, SIDES[1])))).collect();
        hot.iter().for_each(|c| self.harden(world, *c));
        hot.len()
    }
}

/// Whether a cell is on the slope of one of these.
fn over([x, _, z]: Cell, fed: &[Volcano]) -> bool {
    fed.iter().any(|v| v.far(x, z) < FOOT as f32 + 20.0)
}

/// How hot it is for somebody whose feet are here: 1 in lava, less beside it.
pub fn heat(world: &World, pos: crate::math::V3) -> f32 {
    let [x, y, z] = crate::math::cell(pos);
    if (0..2).any(|up| world.get_block(x, y + up, z) == LAVA) {
        return 1.0;
    }
    // Only a thin crust or nothing between.
    let beside = SIDES[2..].iter().any(|s| world.get_block(x + s[0], y, z + s[2]) == LAVA);
    if beside { 0.12 } else { 0.0 }
}
