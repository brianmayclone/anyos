//! The calendar of the world: what happens next and when. Nothing is computed
//! between two events, so hours pass quickly while the game was closed.

use alloc::collections::BinaryHeap;
use core::cmp::Reverse;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Event {
    /// A machine has finished its round. The second number says whether the
    /// event is still valid: a change of speed makes a new one.
    Done(u16, u32),
    /// What lies on this belt is at its end.
    Belt(u16),
    /// This cart of this depot has arrived or is free.
    Cart(u16, u8),
    House(u16),
    Weather,
    Minute,
    Trader(u16),
    Studied,
    /// This train has arrived or has finished loading.
    Train(u16),
    /// This airship has arrived or has finished loading.
    Ship(u16),
    /// Settlers reach this place.
    Settle(u8),
    /// This mission reaches its goal.
    Flight(u8),
    /// LOTSE looks at everything.
    Think,
    /// A house has been rebuilt for its next level.
    Raised(u16),
    /// Hand the newspaper to this reading box.
    Paper(u16),
    /// A steam truck of this yard unloads or comes home.
    Truck(u16, u8),
    /// A cart that made room for a large dump truck goes on.
    Way(u16, u8),
    /// The dowser has walked the area.
    Dowsed,
    /// The van of a waste yard is where it wanted to go.
    Van(u16),
    /// This sweeper is done with a heap.
    Swept(u8),
    /// Somebody is with the sick of this house, or they are well again.
    Care(u16),
    /// The ambulance of a station is where it wanted to go.
    Rescue(u16),
    /// The patrol of a station, a thief, or the investigator of a station goes on.
    Patrol(u16),
    Crime,
    Sleuth(u16),
}

#[derive(Default)]
pub struct Calendar {
    pub(super) heap: BinaryHeap<Reverse<(u64, u64, u8, Event)>>,
    /// Time, order, isle and what happens. Events of the same moment happen in the order they were entered.
    pub(super) next: u64,
}

impl Calendar {
    pub fn push(&mut self, at: u64, isle: u8, event: Event) {
        self.heap.push(Reverse((at, self.next, isle, event)));
        self.next += 1;
    }
    pub fn pop_until(&mut self, end: u64) -> Option<(u64, u8, Event)> {
        if self.heap.peek()?.0 .0 > end {
            return None;
        }
        self.heap.pop().map(|Reverse((at, _, isle, event))| (at, isle, event))
    }
}
