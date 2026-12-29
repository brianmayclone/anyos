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
/// Active slopes can sustain more molten cells than an isolated spill.
pub const ERUPTION_MOST: usize = MOST * 2;
/// Additional headroom for an excavated outlet at peak discharge.
const OUTLET_RESERVE: usize = MOST / 4;
/// Seconds between two looks, cells that fill in each and cells looked at.
const BEAT: f32 = 0.2;
const FILLS: usize = 4;
const LOOKS: usize = 96;
/// Blocks it creeps over level ground.
pub const REACH: u8 = 4;
/// A stream fed by the crater can cross a longer terrace between drops.
const ERUPTION_REACH: u8 = 16;
/// Seconds between advances of flowing lava on an erupting slope.
const ERUPTION_BEAT: f32 = BEAT / 3.0;
const FED_RADIUS: f32 = FOOT as f32 + 20.0;
/// Seconds until flowing lava is stone, at least and at most.
const COOLS: [f32; 2] = [28.0, 70.0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// It met water here.
    Hisses(Cell),
    /// This has become so hot that it may catch fire.
    Kindles(Cell),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Ordinary,
    Eruption,
    Outlet,
}

#[derive(Clone, Copy, Debug)]
struct Hot {
    /// Seconds until it is stone, and blocks it may still creep.
    left: f32,
    reach: u8,
    source: Source,
    /// Previous cell along a channel leading back to a reservoir.
    upstream: Option<Cell>,
    /// Last horizontal step, to avoid doubling back on level ground.
    heading: [i8; 2],
    /// Seconds before a detached parcel can move again.
    delay: f32,
}

pub struct Lava {
    flowing: BTreeMap<Cell, Hot>,
    front: VecDeque<Cell>,
    streams: VecDeque<Cell>,
    random: Random,
    wait: f32,
    stream_wait: f32,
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
        Self { flowing: BTreeMap::new(), front: VecDeque::new(), streams: VecDeque::new(), random: Random(seed ^ 0x1A7A), wait: 0.0, stream_wait: 0.0 }
    }

    /// Cells that will be stone some day.
    pub fn flowing(&self) -> usize {
        self.flowing.len()
    }

    /// Take over what still flowed when the world was saved.
    pub fn recall(&mut self, world: &World) {
        let old = world.modifications.iter().filter(|(_, id)| **id == LAVA).map(|(&(x, y, z), _)| [x, y, z]);
        // Saves contain blocks, so recover the slope budget from their position.
        let streams = old.filter_map(|cell| {
            let volcano = world.lines.volcano(cell[0], cell[2]);
            if volcano.is_some_and(|v| v.holds(cell)) {
                return None;
            }
            let slope = volcano.is_some_and(|v| v.far(cell[0], cell[2]) < FED_RADIUS);
            Some((cell, if slope { Source::Eruption } else { Source::Ordinary }))
        });
        for (cell, source) in streams.take(MOST * 4) {
            let left = self.cooling();
            self.flowing.insert(cell, Hot { left, reach: 0, source, upstream: None, heading: [0; 2], delay: 0.0 });
        }
    }

    /// Whether lava may enter a cell. During an eruption it melts its way
    /// through the stone of the one before.
    fn free(&self, world: &World, cell: Cell, fed: &[Volcano]) -> bool {
        let id = at(world, cell);
        if !(1..250).contains(&cell[1]) || !world.is_loaded(cell[0], cell[2]) {
            return false;
        }
        yields(id) || id == BASALT && later(world, cell) && feeding(cell, fed).is_some()
    }

    fn cooling(&mut self) -> f32 {
        COOLS[0] + self.random.unit() * (COOLS[1] - COOLS[0])
    }

    /// `rain` cools what lies open. Lava on the slopes of the volcanoes in
    /// `fed` stays hot, it gets new one from above.
    pub fn step(&mut self, world: &mut World, fed: &[Volcano], rain: f32, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        for cell in core::mem::take(&mut world.stirred) {
            let on_slope = feeding(cell, fed).is_some();
            if on_slope && at(world, cell) == AIR && later(world, cell) {
                // Recheck the exposed face before the backlog on the slope.
                for side in SIDES {
                    let source = step(cell, side);
                    if at(world, source) == LAVA && self.streams.len() < MOST * 8 {
                        self.streams.push_front(source);
                    }
                }
                continue;
            }
            if let Some(hot) = self.flowing.get(&cell).filter(|_| on_slope) {
                if self.streams.len() < MOST * 8 {
                    match hot.source {
                        Source::Outlet => self.streams.push_front(cell),
                        _ => self.streams.push_back(cell),
                    }
                }
            } else if self.front.len() < MOST * 8 {
                self.front.push_back(cell);
            }
        }
        self.stream_wait -= dt;
        if self.stream_wait <= 0.0 && !self.streams.is_empty() {
            self.stream_wait = ERUPTION_BEAT;
            let mut streams = core::mem::take(&mut self.streams);
            self.creep(world, fed, &mut signs, &mut streams);
            self.streams = streams;
        }
        self.wait -= dt;
        if self.wait <= 0.0 && (!self.front.is_empty() || !self.flowing.is_empty()) {
            self.wait = BEAT;
            let mut front = core::mem::take(&mut self.front);
            self.creep(world, fed, &mut signs, &mut front);
            self.front = front;
            self.cool(world, fed, rain, &mut signs);
        }
        signs
    }

    /// Only a continuous hot channel can replenish a moving cell. A cut,
    /// a cooled section or an unloaded bank interrupts the supply.
    fn supplied(&self, world: &World, mut cell: Cell) -> bool {
        for _ in 0..MOST {
            let Some(from) = self.flowing.get(&cell).and_then(|h| h.upstream) else { return false };
            if !world.is_loaded(from[0], from[2]) || at(world, from) != LAVA {
                return false;
            }
            if !later(world, from) || crater(world, from) {
                return true;
            }
            cell = from;
        }
        false
    }

    /// One detached voxel can leave one deposit. Prefer the previous
    /// direction on a terrace, but take a drop whenever the route offers it.
    fn transfer(&mut self, world: &mut World, cell: Cell, ways: &[(Cell, u8)], signs: &mut Vec<Sign>) -> bool {
        let mut hot = self.flowing[&cell];
        let [dx, dz] = hot.heading;
        let forward = step(cell, [dx as i32, 0, dz as i32]);
        let back = step(cell, [-(dx as i32), 0, -(dz as i32)]);
        let start = self.random.next() as usize % ways.len();
        let choice = ways.iter().find(|(to, _)| *to == forward).or_else(|| {
            ways[start..].iter().chain(&ways[..start]).find(|(to, _)| {
                *to != back || self.free(world, step(*to, SIDES[0]), &[])
            })
        });
        let Some(&(to, reach)) = choice else { return false };
        if cell[1] == to[1] {
            hot.heading = [(to[0] - cell[0]) as i8, (to[2] - cell[2]) as i8];
        }
        // A detached column can topple onto a shelf. Once spread out,
        // it has no pressure left to drive it across the shelf.
        hot.reach = if at(world, step(cell, SIDES[0])) == LAVA { 0 } else { reach.min(REACH) };
        hot.upstream = None;
        hot.left -= BEAT;
        hot.delay = BEAT * (1.0 + 2.0 * (1.0 - hot.left / COOLS[1]));
        self.flowing.remove(&cell);
        self.flowing.insert(to, hot);
        world.set_block(cell[0], cell[1], cell[2], AIR);
        world.set_block(to[0], to[1], to[2], LAVA);
        self.quench(world, to, signs);
        true
    }

    /// Fill the next cells, the oldest first.
    fn creep(&mut self, world: &mut World, fed: &[Volcano], signs: &mut Vec<Sign>, queue: &mut VecDeque<Cell>) {
        if queue.is_empty() {
            return;
        }
        let mut counts = [0; 3];
        for hot in self.flowing.values() {
            counts[hot.source as usize] += 1;
        }
        let mut filled = 0;
        for _ in 0..queue.len().min(LOOKS) {
            let Some(cell) = queue.pop_front() else { break };
            // Around a cell that changed as well as in it.
            if !world.is_loaded(cell[0], cell[2]) {
                continue;
            }
            if at(world, cell) != LAVA {
                self.flowing.remove(&cell);
                let near = SIDES.iter().map(|s| step(cell, *s)).filter(|c| at(world, *c) == LAVA);
                near.for_each(|c| queue.push_back(c));
                continue;
            }
            if self.quench(world, cell, signs) {
                continue;
            }
            let volcano = feeding(cell, fed);
            let natural = !later(world, cell) || crater(world, cell);
            if !natural && !self.flowing.contains_key(&cell) {
                // From a saved world, or it fell from the sky.
                let left = self.cooling();
                let source = if volcano.is_some() { Source::Eruption } else { Source::Ordinary };
                self.flowing.insert(cell, Hot { left, reach: 0, source, upstream: None, heading: [0; 2], delay: 0.0 });
                counts[source as usize] += 1;
            }
            for side in SIDES {
                let next = step(cell, side);
                if !matches!(at(world, next), AIR | LAVA | WATER | BASALT | block::STONE) {
                    signs.push(Sign::Kindles(next));
                }
            }
            // Only a replenished stream can remelt a previous deposit.
            let supplied = natural || self.supplied(world, cell);
            let melts = if supplied { fed } else { &[] };
            // It waits for the land beside it, else it would leave its way.
            let falls = self.free(world, step(cell, SIDES[0]), melts);
            if !falls && SIDES[2..].iter().any(|s| !world.is_loaded(cell[0] + s[0], cell[2] + s[2])) {
                queue.push_back(cell);
                continue;
            }
            let reach = if natural { REACH } else { self.flowing.get(&cell).map_or(0, |h| h.reach) };
            let ways = self.ways(world, cell, natural, reach, melts, volcano);
            if ways.is_empty() {
                continue;
            }
            if !supplied {
                if self.flowing[&cell].delay > 0.0 {
                    queue.push_back(cell);
                    continue;
                }
                if self.transfer(world, cell, &ways, signs) {
                    filled += 1;
                    if filled >= FILLS { break }
                }
                continue;
            }
            let slope_count = counts[Source::Eruption as usize] + counts[Source::Outlet as usize];
            let (source, full) = if volcano.is_none() {
                (Source::Ordinary, counts[Source::Ordinary as usize] >= MOST)
            } else if self.flowing.get(&cell).is_some_and(|h| h.source == Source::Outlet)
                || ways.iter().any(|&([x, y, z], _)| world.modifications.get(&(x, y, z)) == Some(&AIR)) {
                (Source::Outlet, slope_count >= ERUPTION_MOST + OUTLET_RESERVE)
            } else {
                (Source::Eruption, slope_count >= ERUPTION_MOST)
            };
            if full {
                queue.push_back(cell);
                continue;
            }
            // A stream is as old as where it comes from, else it would never end.
            let old = self.flowing.get(&cell).filter(|_| !natural).map(|h| h.left);
            for (to, reach) in ways {
                let left = self.cooling().min(old.unwrap_or(COOLS[1]));
                self.flowing.insert(to, Hot { left, reach, source, upstream: Some(cell), heading: [0; 2], delay: 0.0 });
                counts[source as usize] += 1;
                world.set_block(to[0], to[1], to[2], LAVA);
                filled += 1;
            }
            if filled >= FILLS {
                break;
            }
        }
    }

    /// Where it goes from here, and how far beyond.
    fn ways(&mut self, world: &World, cell: Cell, natural: bool, reach: u8, fed: &[Volcano], volcano: Option<&Volcano>) -> Vec<(Cell, u8)> {
        let below = step(cell, SIDES[0]);
        let after_drop = if volcano.is_some() { ERUPTION_REACH } else { REACH };
        if self.free(world, below, fed) {
            return alloc::vec![(below, after_drop)];
        }
        let column = !natural && at(world, below) == LAVA;
        // A fed column can spill sideways onto a ledge cut into the flank.
        // It still falls straight down where there is air beside the column.
        let reach = if column && volcano.is_some() { after_drop } else { reach };
        if reach == 0 || column && volcano.is_none() {
            return Vec::new();
        }
        let sides: Vec<Cell> = SIDES[2..].iter().map(|s| step(cell, *s))
            .filter(|c| self.free(world, *c, fed) && (!column || block::is_solid(at(world, step(*c, SIDES[0])))))
            .collect();
        let drops: Vec<Cell> = sides.iter().copied().filter(|c| self.free(world, step(*c, SIDES[0]), fed)).collect();
        if let Some(v) = volcano {
            // Follow one channel across each terrace, heading away from the
            // crater on equally steep routes, preferring an excavated outlet.
            let (choices, remaining) = if drops.is_empty() { (&sides, reach - 1) } else { (&drops, after_drop) };
            return choices.iter().max_by_key(|c| {
                let (dx, dz) = (c[0] - v.pos[0], c[2] - v.pos[2]);
                (world.modifications.get(&(c[0], c[1], c[2])) == Some(&AIR), dx * dx + dz * dz)
            }).map(|&c| (c, remaining)).into_iter().collect();
        }
        if drops.is_empty() {
            return sides.into_iter().map(|c| (c, reach.min(REACH) - 1)).collect();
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
        // Propagate loss of supply one link per beat, even in a sealed
        // pocket. Checking only the parent keeps this pass bounded.
        let mut cut = Vec::new();
        for (&cell, hot) in &self.flowing {
            let Some(from) = hot.upstream else { continue };
            if !world.is_loaded(from[0], from[2]) { continue }
            if at(world, from) != LAVA || self.flowing.get(&from).is_some_and(|h| h.upstream.is_none()) {
                cut.push(cell);
            }
        }
        for cell in cut {
            self.flowing.get_mut(&cell).unwrap().upstream = None;
        }
        let mut done = Vec::new();
        for (&cell, hot) in &mut self.flowing {
            hot.delay = (hot.delay - BEAT).max(0.0);
            // Land nobody is near has only its list of changes.
            let known = world.is_loaded(cell[0], cell[2]);
            if known && at(world, cell) != LAVA {
                done.push(cell);
            } else if hot.upstream.is_none() || feeding(cell, fed).is_none() {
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

/// The erupting volcano feeding this slope.
fn feeding([x, _, z]: Cell, fed: &[Volcano]) -> Option<&Volcano> {
    fed.iter().find(|v| v.far(x, z) < FED_RADIUS)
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
