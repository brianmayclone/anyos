//! Oldest weather sample first. Park unchanged layers until the weather
//! or their surroundings change. Keep the original clock across a backlog.
use super::{column, key, sides, Cell, Rain, WORK};

impl Rain {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn column_changed(&mut self, x: i32, z: i32) {
        if self.wet.range([x, z, i32::MIN]..=[x, z, i32::MAX]).next().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(super) fn parked(&self, c: Cell) -> bool {
        self.sleeping.contains(&column(c))
    }

    pub(super) fn resume(&mut self, c: Cell) {
        if self.pending.remove(&column(c)) {
            let k = key(c);
            self.active.insert(k, self.transition);
            self.queue.insert((self.transition.time.to_bits(), k));
        } else if self.sleeping.remove(&column(c)) {
            self.schedule(c, false);
        }
    }

    pub(super) fn schedule(&mut self, c: Cell, sleep: bool) {
        let k = key(c);
        self.remove_clock(c);
        self.active.insert(k, self.clock);
        if sleep && self.pending.is_empty() {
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
            self.pending.remove(&column(c));
        }
    }

    pub(super) fn edit(&mut self, cell @ [x, _, z]: Cell) {
        self.column_changed(x, z);
        if self.sleeping.is_empty() && self.pending.is_empty() {
            return;
        }
        // A bank can shed rain into the adjacent column. Its height
        // matters even when the edited block is well above the water.
        for [a, _, b] in sides(cell).into_iter().chain([cell]) {
            let span = [a, b, i32::MIN]..=[a, b, i32::MAX];
            // The new roof or bank must not receive precipitation from
            // before the edit while this column was waiting its turn.
            while let Some(&k) = self.pending.range(span.clone()).next() {
                self.schedule(column(k), false);
            }
            while let Some(&k) = self.sleeping.range(span.clone()).next() {
                self.resume(column(k));
            }
        }
    }

    pub(super) fn advance(&mut self, fall: f32, dt: f32) {
        if fall != self.fall {
            // Move the entire index in constant time. Until it has drained,
            // no new sleepers enter it. Later changes are already counted
            // by the two integrated clocks, including for the last pit.
            if self.pending.is_empty() {
                self.pending = core::mem::take(&mut self.sleeping);
                self.transition = self.clock;
            }
            self.fall = fall;
        }
        for _ in 0..WORK {
            let Some(&k) = self.pending.first() else { break };
            self.resume(column(k));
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
        let before = if self.pending.contains(&column(c)) {
            self.transition
        } else {
            self.active[&key(c)]
        };
        ((self.clock.time - before.time) as f32, (self.clock.rain - before.rain) as f32)
    }
}
