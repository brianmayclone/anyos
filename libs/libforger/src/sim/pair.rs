//! The bench at the still lake. Whoever sits down takes the rod of that side.
//! As long as somebody is there, the line of the other rod lies out as well.

use alloc::vec::Vec;

use super::{Cell, Sim};
use crate::block;
use crate::land::cove::AHEAD;
use crate::life::Person;
use crate::math::{add, scale, V3};

/// Two rods in their forks have a line like people with the numbers from here.
pub const RESTS: u32 = u32::MAX - 1;

#[derive(Default)]
pub struct Pair([Option<u32>; 2]);

impl Pair {
    pub(super) fn leave(&mut self, person: u32) {
        self.0.iter_mut().filter(|s| **s == Some(person)).for_each(|s| *s = None);
    }
}

impl Sim {
    pub fn sits(&self, person: u32) -> bool {
        self.pair.0.contains(&Some(person))
    }

    /// The seat of somebody, in the form of a craft.
    pub(super) fn paired(&self, person: u32) -> Option<(u32, V3)> {
        let i = self.pair.0.iter().position(|s| *s == Some(person))?;
        Some((RESTS + i as u32, [0.0; 3]))
    }

    /// Sit down at a part of the bench, or beside whoever sits there.
    pub fn sit(&mut self, person: u32, at: Cell) -> bool {
        let Some(cove) = self.world.lines.cove().filter(|_| matches!(self.world.get_block(at[0], at[1], at[2]), block::BENCH..=block::RODS)) else { return false };
        if self.riding(person).is_some() {
            return false;
        }
        let side = cove.side(at);
        let Some(i) = [side, 1 - side].into_iter().find(|i| self.pair.0[*i].is_none()) else { return false };
        self.pair.0[i] = Some(person);
        self.angling.lines.retain(|l| l.person != person && l.person != RESTS + i as u32);
        self.toss(person);
        true
    }

    /// Lay the own line out again, beside the other one.
    pub fn toss(&mut self, person: u32) {
        let (Some(cove), Some(i)) = (self.world.lines.cove(), self.pair.0.iter().position(|s| *s == Some(person))) else { return };
        if self.open_water(cove.seat(i)) {
            self.angling.toss(&self.world, person, cove.seat(i), AHEAD);
        }
    }

    fn open_water(&self, from: V3) -> bool {
        let p = add(from, scale(AHEAD, 8.0));
        self.world.frozen(p[0], p[2]) <= 0.0
    }

    /// Everybody who may have a line out: people, and rods in their forks.
    pub(super) fn anglers(&mut self, people: &[Person]) -> Vec<Person> {
        let mut all = people.to_vec();
        for i in 0..2 {
            // Somebody who has gone does not keep the seat.
            if self.pair.0[i].is_some_and(|who| people.iter().all(|p| p.id != who)) {
                self.pair.0[i] = None;
            }
        }
        for p in &mut all {
            if self.sits(p.id) {
                p.hand = block::ROD;
            }
        }
        let (Some(cove), true) = (self.world.lines.cove(), self.pair.0.iter().any(Option::is_some)) else { return all };
        for i in (0..2).filter(|i| self.pair.0[*i].is_none()) {
            let (id, pos) = (RESTS + i as u32, cove.rest(i));
            all.push(Person { id, pos, ahead: AHEAD, hand: block::ROD, mortal: false });
            if self.open_water(pos) {
                self.angling.toss(&self.world, id, pos, AHEAD);
            }
        }
        all
    }
}
