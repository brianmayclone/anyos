//! Conservative exchange only between loaded excavations. The ordinary
//! block remains a compatibility marker for old saves and full layers.
use super::{column, key, sides, Cell, Rain, World, AIR, WATER};
use core::ops::Bound::{Excluded, Unbounded};

const BUDGET: usize = 96;
const STILL: f32 = 0.00001;

impl Rain {
    pub fn visible(&self) -> impl Iterator<Item = (Cell, f32)> + '_ {
        self.wet.iter().copied().map(column).map(|c| (c, self.stored[&c]))
    }

    fn level(&self, cell: Cell) -> Option<f32> {
        self.active.contains_key(&key(cell)).then(|| self.stored[&cell])
    }

    pub(super) fn stir(&mut self, cell @ [x, y, z]: Cell) {
        if self.stored[&cell] > 0.0 || self.wet.contains(&column(cell)) {
            self.revision = self.revision.wrapping_add(1);
        }
        if self.stored[&cell] > 0.0 {
            self.wet.insert(column(cell));
            self.moving.insert(cell);
        } else {
            self.wet.remove(&column(cell));
        }
        for c in sides(cell).into_iter().chain([[x, y + 1, z]]) {
            if self.wet.contains(&column(c)) {
                self.moving.insert(c);
            }
        }
    }
}

impl World {
    /// Block edits precede this message. Never echo a received level.
    pub fn receive_rain(&mut self, cell @ [x, y, z]: Cell, amount: Option<f32>) {
        if self.rain.stored.get(&cell).copied() == amount {
            return;
        }
        // A guest may already have meshed the preceding edit as lake water.
        if self.rain.stored.contains_key(&cell) != amount.is_some() && self.get_block(x, y, z) == WATER {
            if let Some(chunk) = self.chunks.get_mut(&key(cell).0) {
                chunk.dirty = true;
            }
        }
        if let Some(v) = amount {
            self.rain.stored.insert(cell, v);
            if self.known(x, z) {
                self.rain.wake(cell);
            }
        } else {
            self.rain.forget(cell, false);
        }
    }

    pub(super) fn rain_level(&mut self, cell @ [x, y, z]: Cell, level: f32, moving: bool) {
        let old = self.rain.stored[&cell];
        if old == level {
            return;
        }
        self.rain.resume(cell);
        let id = self.get_block(x, y, z);
        if (level == 1.0 && id == AIR) || (level == 0.0 && id == WATER) {
            // Conversion must not reset the precipitation clock mid-transfer.
            let before = self.rain.active[&key(cell)];
            self.set_block(x, y, z, if level == 1.0 { WATER } else { AIR });
            self.rain.active.insert(key(cell), before);
            self.rain.queue.insert((before.time.to_bits(), key(cell)));
        }
        self.rain.stored.insert(cell, level);
        if level == 0.0 {
            self.rain.resume([x, y - 1, z]);
        }
        if level == 1.0 {
            self.rain.resume([x, y + 1, z]);
        }
        if moving {
            self.rain.stir(cell);
        } else {
            if level > 0.0 {
                self.rain.wet.insert(column(cell));
            } else {
                self.rain.wet.remove(&column(cell));
            }
            self.rain.revision = self.rain.revision.wrapping_add(1);
        }
        if self.hosting {
            self.rain.changed.insert(cell);
        }
    }

    /// The work list is sampled before moving anything. A new wave front
    /// advances at most one dry cell per tick, independent of coordinates.
    pub fn flow_rain(&mut self, dt: f32) {
        if dt <= 0.0 || self.rain.moving.is_empty() {
            return;
        }
        let mut batch = [[0; 3]; BUDGET];
        let count = self.rain.moving.len().min(BUDGET);
        for slot in &mut batch[..count] {
            let r = &mut self.rain;
            let c = r.cursor.and_then(|c| r.moving.range((Excluded(c), Unbounded)).next())
                .or_else(|| r.moving.first()).copied().unwrap();
            r.moving.remove(&c);
            r.cursor = Some(c);
            *slot = c;
        }
        for &c @ [x, y, z] in &batch[..count] {
            let mut amount = self.rain.stored[&c];
            if amount == 0.0 {
                continue;
            }
            let below = [x, y - 1, z];
            if let Some(lower) = self.rain.level(below) {
                if lower < 1.0 {
                    let drop = amount.min(1.0 - lower).min(dt * 8.0);
                    self.rain_level(below, lower + drop, true);
                    amount -= drop;
                    if lower + drop < 1.0 {
                        self.rain_level(c, amount, true);
                        continue;
                    }
                }
            }
            // Share the outflow among all lower neighbours without favouring
            // the first compass direction or overshooting a common surface.
            let mut out = [0.0; 4];
            let mut n = 0;
            for (i, near) in sides(c).into_iter().enumerate() {
                if let Some(v) = self.rain.level(near) {
                    if amount - v > STILL {
                        out[i] = amount - v;
                        n += 1;
                    }
                }
            }
            let rate = (dt * 9.0).min(1.0 / (n + 1) as f32);
            for (near, difference) in sides(c).into_iter().zip(out) {
                if difference > 0.0 {
                    let portion = difference * rate;
                    self.rain_level(near, self.rain.stored[&near] + portion, true);
                    amount -= portion;
                }
            }
            self.rain_level(c, amount, true);
        }
    }
}
