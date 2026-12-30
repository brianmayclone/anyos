//! Oldest weather sample first. Park unchanged layers until the weather
//! or their surroundings change. Keep the original clock across a backlog.
use super::{key, sides, Cell, Clock, Rain, WORK};
// Group parked cells by vertical column, so editing a bank or roof
// never walks the world's other pits.
fn column([x, y, z]: Cell) -> Cell {
    [x, z, y]
}

impl Rain {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn column_changed(&mut self, x: i32, z: i32) {
        if self.wet.range([x, i32::MIN, z]..=[x, i32::MAX, z]).any(|c| c[2] == z) {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(super) fn parked(&self, c: Cell) -> bool {
        self.sleeping.contains(&column(c))
    }

    pub(super) fn resume(&mut self, c: Cell) {
        if self.sleeping.remove(&column(c)) {
            self.schedule(c, false);
        }
    }

    pub(super) fn schedule(&mut self, c: Cell, sleep: bool) {
        let k = key(c);
        self.remove_clock(c);
        self.active.insert(k, self.clock);
        if sleep {
            self.sleeping.insert(column(c));
        } else {
            self.queue.insert((self.clock.time.to_bits(), k));
        }
    }

    pub(super) fn remove_clock(&mut self, c: Cell) {
        let k = key(c);
        if let Some(old) = self.active.remove(&k) {
            self.queue.remove(&(old.time.to_bits(), k));
            self.sleeping.remove(&column(c));
        }
    }

    pub(super) fn edit(&mut self, cell @ [x, _, z]: Cell) {
        self.column_changed(x, z);
        if self.sleeping.is_empty() {
            return;
        }
        // A bank can shed rain into the adjacent column. Its height
        // matters even when the edited block is well above the water.
        for [a, _, b] in sides(cell).into_iter().chain([cell]) {
            let span = [a, b, i32::MIN]..=[a, b, i32::MAX];
            while let Some(&k) = self.sleeping.range(span.clone()).next() {
                self.resume(column(k));
            }
        }
    }

    pub(super) fn advance(&mut self, fall: f32, dt: f32) {
        if fall != self.fall {
            while let Some(&k) = self.sleeping.first() {
                self.resume(column(k));
            }
            self.fall = fall;
        }
        self.clock.time += dt as f64;
        self.clock.rain += (fall * dt) as f64;
    }

    pub(super) fn due(&self) -> Option<Cell> {
        let &(time, (_, c)) = self.queue.first()?;
        let period = if self.fall == 0.0 { 0.25 } else { 0.05 };
        let age = self.clock.time - f64::from_bits(time);
        // Non-negative clock values sort in the same order as their bits.
        // Spread the first sweep of many separate pits over the ticks.
        (age >= period || (time == 0 && self.queue.len() > WORK)).then_some(c)
    }

    pub(super) fn elapsed(&self, c: Cell) -> (f32, f32) {
        let before = self.active[&key(c)];
        ((self.clock.time - before.time) as f32, (self.clock.rain - before.rain) as f32)
    }
}
