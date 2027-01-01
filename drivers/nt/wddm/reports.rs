// SPDX-License-Identifier: MIT
//! What waits between the interrupt of a card and the thread that takes it.
use alloc::collections::VecDeque;

pub struct Waiting<T> {
    all: VecDeque<T>,
    most: usize,
    /// Somebody takes them.
    wanted: bool,
    lost: u32,
}
impl<T> Waiting<T> {
    pub fn new(most: usize) -> Self {
        Self { all: VecDeque::with_capacity(most), most, wanted: false, lost: 0 }
    }
    /// Takes no memory.
    pub fn add(&mut self, one: T) {
        if !self.wanted {
            return;
        }
        if self.all.len() < self.most {
            self.all.push_back(one);
        } else {
            self.lost += 1;
        }
    }
    /// Without somebody who takes them none stay. The thread sleeps only while there is none.
    pub fn want(&mut self, on: bool) {
        self.wanted = on;
        if !on {
            self.all.clear();
            self.lost = 0;
        }
    }
    pub fn any(&self) -> bool {
        !self.all.is_empty()
    }
    /// The oldest, and how many found no room since the last call
    pub fn take(&mut self) -> (Option<T>, u32) {
        (self.all.pop_front(), core::mem::take(&mut self.lost))
    }
}
