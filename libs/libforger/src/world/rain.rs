//! Rain in excavations. Only cells dug by a player take part, so loading an
//! old world cannot turn its cellars, canals or decorative pools into drains.

use super::{chunk_coord, World};
use alloc::collections::{BTreeMap, BTreeSet};

#[path = "rain/flow.rs"]
mod flow;
#[path = "rain/schedule.rs"]
mod schedule;

use crate::block::{self, AIR, WATER};

type Cell = [i32; 3];

/// Exchange y and z for column queries, and back for the world.
fn column([x, y, z]: Cell) -> Cell {
    [x, z, y]
}

fn sides([x, y, z]: Cell) -> [Cell; 4] {
    [[x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1]]
}

/// At most four surfaces per tick, each bounded even if the trench opens
/// into a cave. A larger connected sheet is treated as open to drainage.
const WORK: usize = 4;
const AREA: usize = 96;
const DEPTH: i32 = 4;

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
    queue: BTreeSet<(u64, Key)>,
    sleeping: BTreeSet<Cell>,
    pending: BTreeSet<Cell>,
    transition: Clock,
    fall: f32,
    revision: u64,
}

impl Rain {
    pub(super) fn wake(&mut self, cell: Cell) {
        if self.stored.contains_key(&cell) {
            self.schedule(cell, false);
            self.stir(cell);
        }
    }

    pub(super) fn forget(&mut self, cell: Cell, hosting: bool) {
        self.edit(cell);
        if self.stored.remove(&cell).is_some() {
            self.remove_clock(cell);
            self.wet.remove(&column(cell));
            self.moving.remove(&cell);
            if hosting {
                self.changed.insert(cell);
            }
        }
    }

    pub(super) fn unload(&mut self, chunk: (i32, i32)) {
        let span = (chunk, [i32::MIN; 3])..=(chunk, [i32::MAX; 3]);
        while let Some((&k, _)) = self.active.range(span.clone()).next() {
            self.remove_clock(k.1);
            if self.wet.remove(&column(k.1)) {
                self.revision = self.revision.wrapping_add(1);
            }
            self.moving.remove(&k.1);
        }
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
        if dt <= 0.0 || self.rain.active.is_empty() {
            return;
        }
        if self.rain.queue.is_empty() && self.rain.pending.is_empty() && self.rain.fall == fall {
            self.flow_rain(dt);
            return;
        }
        self.rain.advance(fall, dt);
        for _ in 0..WORK {
            let Some(cell) = self.rain.due() else { break };
            self.weather_layer(cell);
        }
        self.flow_rain(dt);
    }

    fn weather_layer(&mut self, cell @ [x, y, z]: Cell) {
        let (_, precipitation) = self.rain.elapsed(cell);
        if self.rain.stored[&cell] == 0.0 && precipitation == 0.0 {
            self.rain.schedule(cell, self.rain.fall == 0.0);
            return;
        }
        if !matches!(self.get_block(x, y, z), AIR | WATER) {
            self.rain.forget(cell, self.hosting);
            return;
        }
        let mut cells = [cell; AREA];
        let Some((count, closed)) = self.rim(&mut cells) else {
            self.rain.schedule(cell, false);
            return;
        };
        // An oversized sheet may just have grown past the limit. Its
        // former rim is no longer sealed, including the far end.
        if count == 0 {
            for at in cells {
                self.rain.resume(at);
            }
        }
        let layer = &cells[..count.max(1)];
        let sample = self.rain.elapsed(cell);
        // Sample all losses before changing any blocks. A level surface
        // falling uniformly needs neither a flow pass nor neighbour wakes.
        let mut levels = [0.0; AREA];
        let mut still = true;
        let mut shaded = [false; AREA];
        let mut steady = true;
        for (i, &at @ [a, b, d]) in layer.iter().enumerate() {
            let old = self.rain.stored[&at];
            // The time before an edit belonged to the old, stable rim.
            let (elapsed, rain) = if self.rain.parked(at) { sample } else { self.rain.elapsed(at) };
            steady &= (rain - elapsed * self.rain.fall).abs() < 1e-7;
            let bed = self.rain_bed(at);
            let covered = self.get_block(a, b + 1, d) == WATER || self.rain.wet.contains(&column([a, b + 1, d]));
            let falling = bed.is_none() && self.rain.stored.get(&[a, b - 1, d]).is_some_and(|&v| v < 1.0);
            if covered || falling {
                levels[i] = old;
                shaded[i] = covered && !falling;
                still = false;
                continue;
            }
            let enclosed = closed && bed.is_some();
            let mut intake = 0.0;
            if enclosed && rain > 0.0 && self.top(a, d) <= b {
                let banks = sides(at).into_iter()
                    .filter(|&[u, _, v]| self.is_solid(u, b, v) && self.top(u, v) <= b + DEPTH)
                    .count();
                intake = rain * (0.105 + 0.015 * banks as f32);
            }
            let loss = match bed {
                _ if !enclosed => 0.5,
                Some(block::SAND | block::GRAVEL) => 0.05,
                Some(block::DIRT | block::GRASS) => 0.026,
                _ => 0.009,
            };
            levels[i] = (old + intake - elapsed * loss).clamp(0.0, 1.0);
            still &= levels[i] == levels[0] && old == self.rain.stored[&cell];
        }
        for (i, (&at, &level)) in layer.iter().zip(&levels).enumerate() {
            let old = self.rain.stored[&at];
            self.rain_level(at, level, !still);
            // Do not park a sample spanning a change in precipitation.
            let rest = shaded[i] || (level == 0.0 && self.rain.fall == 0.0)
                || (steady && still && level == old && (level == 1.0 || level == 0.0));
            self.rain.schedule(at, rest);
        }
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
    fn rim(&self, todo: &mut [Cell; AREA]) -> Option<(usize, bool)> {
        let [x, y, z] = todo[0];
        let mut closed = self.rain_bed(todo[0]).is_some() || self.rain.active.contains_key(&key([x, y - 1, z]));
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
                    closed = false;
                    continue;
                }
                if todo[..end].contains(&c) {
                    continue;
                }
                if end == AREA {
                    return Some((0, false));
                }
                if self.rain_bed(c).is_none() && !self.rain.active.contains_key(&key([x, y - 1, z])) {
                    closed = false;
                }
                todo[end] = c;
                end += 1;
            }
        }
        Some((end, closed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Chunk;

    #[test]
    fn idle_pits_leave_the_weather_queue_and_only_the_changed_bank_wakes() {
        let mut world = World::new(0);
        world.chunks.insert((0, 0), Chunk::new());
        for x in [3, 10] {
            world.set_block(x, 79, 8, block::STONE);
            for [a, b, d] in sides([x, 80, 8]) {
                world.set_block(a, b, d, block::STONE);
            }
            world.catch_rain([x, 80, 8], 0.0);
        }
        world.collect_rain(0.0, 0.25);
        assert!(world.rain.queue.is_empty());
        for _ in 0..240 {
            world.collect_rain(1.0, 0.05);
        }
        assert!(world.rain.queue.is_empty());
        assert!(world.rain.moving.is_empty());
        assert_eq!(world.rain.wet.len(), 2);
        world.set_block(4, 80, 8, AIR);
        assert_eq!(world.rain.queue.len(), 1);
        assert!(world.rain.parked([10, 80, 8]));
        world.collect_rain(1.0, 0.05);
        assert!(world.rain.stored[&[3, 80, 8]] < 1.0);
    }

    #[test]
    fn a_rain_front_wakes_a_bounded_batch_and_keeps_the_first_drop() {
        let mut r = Rain::default();
        for z in 0..1200 {
            let c = [3, 80, z];
            r.stored.insert(c, 0.0);
            r.schedule(c, true);
        }
        r.advance(1.0, 0.01);
        assert_eq!(r.queue.len(), WORK);
        assert_eq!(r.pending.len(), 1200 - WORK);
        r.advance(0.0, 0.02);
        assert_eq!(r.queue.len(), 2 * WORK);
        for _ in 2..300 {
            r.advance(0.0, 0.01);
        }
        assert!(r.pending.is_empty());
        assert_eq!(r.queue.len(), 1200);
        assert_eq!(r.elapsed([3, 80, 1199]), r.elapsed([3, 80, 0]));
        assert_eq!(r.elapsed([3, 80, 1199]).1, 0.01);
    }

    #[test]
    fn opening_a_roof_mid_front_does_not_collect_earlier_rain() {
        let mut world = World::new(0);
        world.chunks.insert((0, 0), Chunk::new());
        let c = [10, 80, 8];
        world.set_block(10, 79, 8, block::STONE);
        world.set_block(10, 90, 8, block::STONE);
        for [a, b, d] in sides(c) {
            world.set_block(a, b, d, block::STONE);
        }
        world.catch_rain(c, 0.0);
        world.collect_rain(0.0, 0.25);
        for z in 0..16 {
            world.rain.stored.insert([1, 80, z], 0.0);
            world.rain.schedule([1, 80, z], true);
        }
        world.rain.advance(1.0, 1.0);
        assert!(world.rain.pending.contains(&column(c)));
        world.set_block(10, 90, 8, AIR);
        world.rain.advance(1.0, 0.05);
        world.weather_layer(c);
        assert!((world.rain.stored[&c] - 0.156 * 0.05).abs() < 0.00001);
    }

    #[test]
    fn repeated_network_levels_leave_the_cached_surface_intact() {
        let mut world = World::new(0);
        world.chunks.insert((0, 0), Chunk::new());
        world.receive_rain([2, 80, 2], Some(0.5));
        world.flow_rain(0.05);
        let before = world.rain.revision();
        world.receive_rain([2, 80, 2], Some(0.5));
        assert_eq!(before, world.rain.revision());
        assert!(world.rain.moving.is_empty());
    }
}
