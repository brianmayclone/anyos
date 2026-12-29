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
}

#[derive(Default)]
pub struct Calendar {
    pub(super) heap: BinaryHeap<Reverse<(u64, u64, Event)>>,
    /// Events of the same moment happen in the order they were entered.
    pub(super) next: u64,
}

impl Calendar {
    pub fn push(&mut self, at: u64, event: Event) {
        self.heap.push(Reverse((at, self.next, event)));
        self.next += 1;
    }
    pub fn pop_until(&mut self, end: u64) -> Option<(u64, Event)> {
        if self.heap.peek()?.0 .0 > end {
            return None;
        }
        self.heap.pop().map(|Reverse((at, _, event))| (at, event))
    }
}
