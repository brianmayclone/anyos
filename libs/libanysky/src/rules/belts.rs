//! Belts carry one piece a field and need a second for it, so 60 a minute.
//! What cannot go on waits until the place ahead becomes free.

use super::goods::Good;
use super::island::{index, inside, place, Item, Top};
use super::time::Event;
use super::world::World;

pub const STEP: u64 = 1000;

impl World {
    fn put(&mut self, i: usize, good: Good, from: u8) {
        self.fields[i].item = Some(Item { good, since: self.now, stuck: false, from });
        self.at(self.now + STEP, Event::Belt(i as u16));
    }

    /// Pass a piece from a field to the one at this side of it.
    fn hand(&mut self, [x, y]: [i32; 2], side: u8, good: Good) -> bool {
        let [nx, ny] = World::neighbour(x, y, side);
        if !inside(nx, ny) {
            return false;
        }
        let f = self.field(nx, ny);
        if !(if f.building > 0 { self.touches(x, y, side) } else { self.joins(x, y, side) }) {
            return false;
        }
        if f.building > 0 {
            return self.give(f.building - 1, good);
        }
        let open = match f.top {
            Top::Belt(to) => to != (side + 2) % 4,
            Top::Splitter(to) => to == side,
            _ => false,
        };
        if open && f.item.is_none() {
            self.put(index(nx, ny), good, (side + 2) % 4);
            return true;
        }
        false
    }

    pub(super) fn belt_end(&mut self, i: usize) {
        let Some(f) = self.fields.get(i).copied() else { return };
        let Some(item) = f.item.filter(|t| t.since + STEP <= self.now) else { return };
        let at = place(i);
        let gone = match f.top {
            Top::Belt(to) => self.hand(at, to, item.good),
            Top::Splitter(to) => {
                // Left, ahead, right; the next piece begins one further.
                let side = (0..3).map(|k| (f.turn + k) % 3).find(|k| self.hand(at, (to + 3 + k) % 4, item.good));
                if let Some(k) = side {
                    self.fields[i].turn = (k + 1) % 3;
                }
                side.is_some()
            }
            _ => true,
        };
        if gone {
            self.fields[i].item = None;
            self.wake(at);
        } else if let Some(t) = &mut self.fields[i].item {
            t.stuck = true;
        }
    }

    /// Whether what lies here could go on to this place.
    fn leads(&self, [x, y]: [i32; 2], to: [i32; 2]) -> bool {
        match self.field(x, y).top {
            Top::Belt(side) => World::neighbour(x, y, side) == to,
            Top::Splitter(side) => (0..4).any(|s| s != (side + 2) % 4 && World::neighbour(x, y, s) == to),
            _ => false,
        }
    }

    /// This field is free now: those who wait for it may move.
    fn wake(&mut self, [x, y]: [i32; 2]) {
        for side in 0..4 {
            let [nx, ny] = World::neighbour(x, y, side);
            let f = self.field(nx, ny);
            if f.building > 0 {
                self.push_out(f.building - 1);
                self.begin(f.building - 1);
            } else if f.item.is_some_and(|t| t.stuck) && self.leads([nx, ny], [x, y]) {
                self.at(self.now, Event::Belt(index(nx, ny) as u16));
            }
        }
    }

    /// This building takes something again.
    pub(super) fn wake_around(&mut self, n: u16) {
        let Some(b) = self.building(n) else { return };
        for ([x, y], side) in b.around() {
            let f = self.fields[index(x, y)];
            if f.item.is_some_and(|t| t.stuck) && self.leads([x, y], World::neighbour(x, y, (side + 2) % 4)) {
                self.at(self.now, Event::Belt(index(x, y) as u16));
            }
        }
    }

    /// Lay finished goods on the belts that lead away.
    pub(super) fn push_out(&mut self, n: u16) {
        let Some(b) = self.building(n) else { return };
        let Some(r) = b.kind.spec().recipe.as_ref().filter(|_| b.done != [0; 2]) else { return };
        for ([x, y], side) in b.around() {
            let f = self.fields[index(x, y)];
            let away = match f.top {
                Top::Belt(to) => to != (side + 2) % 4,
                Top::Splitter(to) => to == side,
                _ => false,
            };
            if !away || f.item.is_some() || !self.touches(x, y, side + 2) {
                continue;
            }
            let Some(b) = self.building_mut(n) else { return };
            // Whatever there is most of, so that no kind blocks the other.
            let k = usize::from(b.done[1] > b.done[0]);
            if b.done[k] == 0 {
                return;
            }
            b.done[k] -= 1;
            self.put(index(x, y), r.gives[k].0, (side + 2) % 4);
        }
    }
}
