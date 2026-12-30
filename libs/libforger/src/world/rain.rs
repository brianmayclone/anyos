//! Rain in excavations. Only cells dug by a player take part, so loading an
//! old world cannot turn its cellars, canals or decorative pools into drains.

use core::ops::Bound::{Excluded, Unbounded};

use super::{chunk_coord, World};
use alloc::collections::{BTreeMap, BTreeSet};

#[path = "rain/flow.rs"]
mod flow;

use crate::block::{self, AIR, WATER};

type Cell = [i32; 3];

fn sides([x, y, z]: Cell) -> [Cell; 4] {
    [[x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1]]
}

/// At most four surfaces per tick, each bounded even if the trench opens
/// into a cave. A larger connected sheet is treated as open to drainage.
const WORK: usize = 4;
const AREA: usize = 96;
const DEPTH: i32 = 4;
const PERIOD: f32 = 0.05;

type Key = ((i32, i32), Cell);

fn key(at @ [x, _, z]: Cell) -> Key {
    ((chunk_coord(x), chunk_coord(z)), at)
}

/// Integrate elapsed time and precipitation separately. A slow round
/// across many holes can span a change of weather.
#[derive(Clone, Copy, Default)]
struct Clock {
    time: f64,
    rain: f64,
}

#[derive(Default)]
pub struct Rain {
    /// A wet cell stays water until it has drained completely.
    pub stored: BTreeMap<Cell, f32>,
    /// Host deltas, including cells replaced by ordinary blocks.
    pub changed: BTreeSet<Cell>,
    wet: BTreeSet<Cell>,
    moving: BTreeSet<Cell>,
    cursor: Option<Cell>,
    active: BTreeMap<Key, Clock>,
    clock: Clock,
    last: Option<Key>,
    work: f32,
}

impl Rain {
    pub(super) fn wake(&mut self, cell: Cell) {
        if self.stored.contains_key(&cell) {
            self.active.insert(key(cell), self.clock);
            self.stir(cell);
        }
    }

    pub(super) fn forget(&mut self, cell: Cell, hosting: bool) {
        if self.stored.remove(&cell).is_some() {
            self.active.remove(&key(cell));
            self.wet.remove(&cell);
            self.moving.remove(&cell);
            if hosting {
                self.changed.insert(cell);
            }
        }
    }

    pub(super) fn unload(&mut self, chunk: (i32, i32)) {
        let span = (chunk, [i32::MIN; 3])..=(chunk, [i32::MAX; 3]);
        while let Some((&k, _)) = self.active.range(span.clone()).next() {
            self.active.remove(&k);
            self.wet.remove(&k.1);
            self.moving.remove(&k.1);
        }
    }

    fn visits(&mut self, fall: f32, dt: f32) -> usize {
        let count = self.active.len();
        if count == 0 || dt <= 0.0 {
            return 0;
        }
        self.clock.time += dt as f64;
        self.clock.rain += (fall * dt) as f64;
        self.work = (self.work + dt * count as f32 / PERIOD).min(WORK.min(count) as f32);
        let visits = self.work as usize;
        self.work -= visits as f32;
        visits
    }

    fn next(&mut self) -> Option<(Cell, f32, f32)> {
        let (&k, &before) = self
            .last
            .and_then(|k| self.active.range((Excluded(k), Unbounded)).next())
            .or_else(|| self.active.first_key_value())?;
        self.last = Some(k);
        self.active.insert(k, self.clock);
        Some((
            k.1,
            (self.clock.time - before.time) as f32,
            (self.clock.rain - before.rain) as f32,
        ))
    }
}

impl World {
    /// Remember the origin of the water separately from the ordinary
    /// blocks sent to guests. Only the host advances this clock.
    pub fn catch_rain(&mut self, cell @ [x, _, z]: Cell, amount: f32) {
        if self.hosting {
            self.rain.changed.insert(cell);
        }
        self.rain.stored.insert(cell, amount);
        if self.known(x, z) {
            self.rain.wake(cell);
        }
    }

    pub fn collect_rain(&mut self, fall: f32, dt: f32) {
        for _ in 0..self.rain.visits(fall, dt) {
            let Some((cell @ [x, y, z], elapsed, precipitation)) = self.rain.next() else {
                break;
            };
            if !self.known(x, z) {
                continue;
            }
            let amount = self.rain.stored[&cell];
            let id = self.get_block(x, y, z);
            if !matches!(id, AIR | WATER) {
                self.rain.forget(cell, self.hosting);
                continue;
            }
            // Lower layers cannot evaporate through the water above them.
            if self.get_block(x, y + 1, z) == WATER || self.rain.wet.contains(&[x, y + 1, z]) {
                continue;
            }
            let bed = self.rain_bed(cell);
            // A falling layer has no soil contact and drains into the lower cell.
            if bed.is_none() && self.rain.stored.get(&[x, y - 1, z]).is_some_and(|&v| v < 1.0) {
                continue;
            }
            if id == AIR && (bed.is_none() || precipitation <= 0.0) && amount == 0.0 {
                continue;
            }
            let enclosed = match bed {
                None => false,
                Some(_) => match self.holds_rain(cell) {
                    Some(holds) => holds,
                    None => continue,
                },
            };
            let mut intake = 0.0;
            if enclosed && precipitation > 0.0 && self.top(x, z) <= y {
                // A higher bank sheds some of its rain into the hole.
                let banks = sides(cell)
                    .into_iter()
                    .filter(|&[a, _, b]| self.is_solid(a, y, b) && self.top(a, b) <= y + DEPTH)
                    .count();
                intake = precipitation * (0.105 + 0.015 * banks as f32);
            }
            let loss = match bed {
                _ if !enclosed => 0.5,
                Some(block::SAND | block::GRAVEL) => 0.05,
                Some(block::DIRT | block::GRASS) => 0.026,
                _ => 0.009,
            };
            let level = (amount + intake - elapsed * loss).clamp(0.0, 1.0);
            self.rain_level(cell, level);
        }
        self.flow_rain(dt);
    }

    fn rain_bed(&self, [x, y, z]: Cell) -> Option<block::Id> {
        for down in 1..=DEPTH {
            let id = self.get_block(x, y - down, z);
            if self.rain.stored.get(&[x, y - down, z]) != Some(&1.0) {
                return (block::is_solid(id) && !block::is_shaped(id)).then_some(id);
            }
        }
        None
    }

    /// Follow the entire rim at this height. Cutting a side channel lets
    /// the layer drain all the way back to its far end. Never load a chunk.
    /// An unloaded neighbour is not a hole. Leave the water alone until
    /// the whole rim can be inspected again.
    fn holds_rain(&self, start: Cell) -> Option<bool> {
        let mut todo = [start; AREA];
        let (mut head, mut end) = (0, 1);
        while head < end {
            let at = todo[head];
            head += 1;
            for c @ [x, y, z] in sides(at) {
                if !self.known(x, z) {
                    return None;
                }
                let id = self.get_block(x, y, z);
                if block::is_solid(id) && !block::is_shaped(id) {
                    continue;
                }
                if !matches!(id, AIR | WATER) || !self.rain.stored.contains_key(&c) {
                    return Some(false);
                }
                if todo[..end].contains(&c) {
                    continue;
                }
                if end == AREA || (self.rain_bed(c).is_none() && !self.rain.active.contains_key(&key([x, y - 1, z]))) {
                    return Some(false);
                }
                todo[end] = c;
                end += 1;
            }
        }
        Some(true)
    }
}
