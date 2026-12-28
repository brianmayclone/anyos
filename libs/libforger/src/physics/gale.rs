//! What a storm does to things that people built and to trees. Wind presses on
//! whatever stands open to it. Parts that reach far out or stand high and thin
//! creak first, then they tear off. Whoever braces walls has nothing to fear.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use super::structure::{at, bears, connected, natural, strength, unsupported};
use super::{centre, step, Cell, SIDES};
use crate::block;
use crate::math::*;
use crate::world::World;

/// Wind that does no harm yet, and what the worst gust adds.
const BREEZE: f32 = 0.74;
const WORST: f32 = 0.36;
/// Seconds of creaking before something tears off.
const WARNING: f32 = 4.0;
/// Blocks that tear off a building at once, and what creaks at a time.
const MOST: usize = 10;
const CREAKS: usize = 24;
/// How far around people it looks.
const AROUND: i32 = 28;
/// Free blocks in front of a wall that give the wind its force.
const FETCH: i32 = 4;

/// What a step of the storm brings.
pub enum Sign {
    /// The part gives way soon.
    Creaks(Cell),
    /// These fly off, and how fast.
    Tears(Vec<Cell>, V3),
    /// The lowest log of a tree breaks, it falls with the wind.
    Topples(Cell, V3),
}

struct Creak {
    cell: Cell,
    left: f32,
    dust: f32,
}

pub struct Gale {
    creaks: Vec<Creak>,
    pause: f32,
    /// The people around have been warned of this storm.
    warned: bool,
    random: Random,
}

/// From 0 for harmless wind to 1 for the worst gust.
pub fn force(wind: [f32; 2]) -> f32 {
    ((length([wind[0], 0.0, wind[1]]) - BREEZE) / WORST).clamp(0.0, 1.0)
}

/// The wall of a cell that the wind meets first.
fn lee(wind: [f32; 2]) -> Cell {
    if wind[0].abs() > wind[1].abs() { [wind[0].signum() as i32, 0, 0] } else { [0, 0, wind[1].signum() as i32] }
}

/// Whether the wind reaches a cell without anything in front of it.
fn open(world: &World, cell: Cell, lee: Cell) -> bool {
    (1..=FETCH).all(|i| !block::is_solid(at(world, [cell[0] - lee[0] * i, cell[1], cell[2] - lee[2] * i])))
}

/// Blocks a thin wall reaches away from what braces it. Heavy walls resist.
fn slender(id: block::Id) -> f32 {
    match block::item(id) {
        block::STONE | block::LIMESTONE | block::FLOWSTONE | block::SANDSTONE | block::COBBLESTONE | block::BRICK | block::BASALT | block::OBSIDIAN => 14.0,
        block::CONCRETE => 20.0,
        block::WOOD_LOG => 13.0,
        block::WOOD_PLANKS => 9.0,
        id if block::is_glass(id) => 5.0,
        _ => 7.0,
    }
}

/// Steps through thin walls to what holds them: the ground, or a wall that
/// stands along the wind.
fn sway(world: &World, parts: &BTreeSet<Cell>, lee: Cell) -> BTreeMap<Cell, u8> {
    let back = lee.map(|v| -v);
    let mut far = BTreeMap::new();
    let mut open = VecDeque::new();
    for &cell in parts {
        let ground = step(cell, SIDES[0]);
        let braced = [lee, back].iter().any(|s| {
            let next = step(cell, *s);
            parts.contains(&next) || bears(at(world, next)) && natural(world, next)
        });
        if braced || bears(at(world, ground)) && natural(world, ground) {
            far.insert(cell, 0);
            open.push_back(cell);
        }
    }
    while let Some(cell) = open.pop_front() {
        let have: u8 = far[&cell];
        for side in SIDES {
            let next = step(cell, side);
            if parts.contains(&next) && !far.contains_key(&next) {
                far.insert(next, have.saturating_add(1));
                open.push_back(next);
            }
        }
    }
    far
}

/// Parts of the building at `start` that do not stand the wind. Only what
/// people built counts, villages were made for their weather.
pub fn weak(world: &World, start: Cell, wind: [f32; 2]) -> BTreeSet<Cell> {
    let force = force(wind);
    if force <= 0.0 || !bears(at(world, start)) || natural(world, start) {
        return BTreeSet::new();
    }
    let Some(parts) = connected(world, start) else { return BTreeSet::new() };
    let lee = lee(wind);
    // In the open everything of its load counts, behind something little.
    let load: BTreeMap<Cell, f32> = parts
        .iter()
        .map(|&c| {
            let above = !block::is_solid(at(world, step(c, SIDES[1])));
            let share = if open(world, c, lee) { 1.0 } else if above && open(world, step(c, SIDES[1]), lee) { 0.6 } else { 0.0 };
            (c, 1.0 - 0.55 * force * share)
        })
        .collect();
    // Next to its hold everything stays.
    let mut out = unsupported(world, &parts, |c| (strength(at(world, c)) as f32 * load[&c]).max(1.0) as u8);
    let far = sway(world, &parts, lee);
    // Only what stands is a sail, the reach of beams is counted above.
    let stands = |c: Cell| [SIDES[0], SIDES[1]].iter().any(|s| parts.contains(&step(c, *s)));
    out.extend(parts.iter().filter(|c| stands(**c) && far.get(*c).is_some_and(|&d| d as f32 > slender(at(world, **c)) * load[*c])));
    out.retain(|&[x, y, z]| world.modifications.contains_key(&(x, y, z)) && block::is_breakable(at(world, [x, y, z])));
    out
}

/// The lowest log of the tree above a place, if it stands in the wind.
fn trunk(world: &World, cell: Cell, wind: [f32; 2]) -> Option<Cell> {
    let mut logs = (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))).flat_map(|(x, z)| (0..6).map(move |y| [cell[0] + x, cell[1] - y, cell[2] + z]));
    let mut low = logs.find(|&c| at(world, c) == block::WOOD_LOG)?;
    while at(world, step(low, SIDES[0])) == block::WOOD_LOG {
        low = step(low, SIDES[0]);
    }
    let high = (0..).take_while(|&i| at(world, [low[0], low[1] + i, low[2]]) == block::WOOD_LOG).count() as i32;
    let ground = step(low, SIDES[0]);
    let middle = [low[0], low[1] + high / 2, low[2]];
    (high >= 4 && natural(world, ground) && bears(at(world, ground)) && open(world, middle, lee(wind))).then_some(low)
}

impl Gale {
    pub fn new(seed: u32) -> Self {
        Self { creaks: Vec::new(), pause: 0.0, warned: false, random: Random(seed ^ 0x6A1E_0077) }
    }

    /// Whether something near `pos` is about to tear off, once in a storm.
    pub fn warns(&mut self, pos: V3) -> bool {
        let new = !self.warned && self.creaks.iter().any(|c| length(sub(centre(c.cell), pos)) < 24.0);
        self.warned |= new;
        new
    }

    /// `people` are the places of the players, the storm rages around them.
    pub fn step(&mut self, world: &World, wind: [f32; 2], people: &[V3], dt: f32) -> Vec<Sign> {
        let mut out = Vec::new();
        self.creak(world, wind, dt, &mut out);
        self.pause -= dt;
        let force = force(wind);
        self.warned &= wind != [0.0; 2];
        if self.pause > 0.0 || force <= 0.0 || people.is_empty() {
            return out;
        }
        self.pause = 0.25;
        // One look at a time, so a storm never costs a picture.
        let near = people[(self.random.unit() * people.len() as f32) as usize % people.len()];
        let [px, py, pz] = cell(near);
        let mut side = || (self.random.unit() * (2 * AROUND + 1) as f32) as i32 - AROUND;
        let (x, z) = (px + side(), pz + side());
        if !world.is_loaded(x, z) {
            return out;
        }
        let low = world.height(x, z);
        let Some(top) = (low + 1..(low + 48).max(py + 32)).rev().map(|y| [x, y, z]).find(|&c| block::is_solid(at(world, c))) else { return out };
        if block::is_leaves(at(world, top)) || !world.modifications.contains_key(&(x, top[1], z)) {
            if force > 0.5 && self.random.unit() < 0.02 {
                if let Some(low) = trunk(world, top, wind) {
                    out.push(Sign::Topples(low, [wind[0], 0.0, wind[1]]));
                }
            }
            return out;
        }
        for cell in weak(world, top, wind) {
            if self.creaks.len() < CREAKS && !self.creaks.iter().any(|c| c.cell == cell) {
                self.creaks.push(Creak { cell, left: WARNING, dust: 0.0 });
            }
        }
        out
    }

    /// Whatever creaks tears off in the end, unless somebody propped it up or
    /// the wind went down.
    fn creak(&mut self, world: &World, wind: [f32; 2], dt: f32, out: &mut Vec<Sign>) {
        let mut due = Vec::new();
        let calm = force(wind) <= 0.0;
        self.creaks.retain_mut(|c| {
            c.dust -= dt;
            // Between two gusts it only waits.
            if !calm {
                c.left -= dt;
            }
            if c.dust <= 0.0 {
                c.dust = 0.9;
                if !calm {
                    out.push(Sign::Creaks(c.cell));
                }
            }
            if c.left <= 0.0 {
                due.push(c.cell);
            }
            c.left > 0.0 && bears(at(world, c.cell))
        });
        let Some(&first) = due.first() else { return };
        let still = weak(world, first, wind);
        let mut torn: Vec<Cell> = due.into_iter().filter(|c| still.contains(c)).collect();
        torn.truncate(MOST);
        if !torn.is_empty() {
            out.push(Sign::Tears(torn, scale([wind[0], 0.35, wind[1]], 8.0)));
        }
    }
}
