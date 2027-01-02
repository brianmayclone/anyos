// SPDX-License-Identifier: MIT
//! Where the images of drivers of graphics cards lie. All of them share one part of the
//! address space, and a driver of a large card takes a tenth of it. So the same file gets
//! its place again at the next start on the same card, if nothing can run there any more.
//!
//! This is only the book. It knows no memory, so the host can test it.
use alloc::vec::Vec;

/// Bus, device and function
pub type Card = (u8, u8, u8);
/// SHA-256 of the file
pub type Hash = [u8; 32];

/// So many images of one card may stay behind. Then its driver starts only after the
/// computer has started again. Small ones do not count until they take this much.
pub const MOST_LEFT: usize = 3;
pub const SMALL: usize = 16 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Used,
    Free,
    /// Something may still run there.
    Left,
}
struct Place {
    card: Card,
    hash: Hash,
    at: u64,
    bytes: usize,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// Too many images of this card stayed behind.
    Left,
    /// No address is left.
    Full,
}

/// What is left of a driver whose control thread has come back
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Rest {
    /// The driver unloaded itself, or refused to load.
    pub unloaded: bool,
    /// It crashed or was cut off, or a thread had to be taken out of it.
    pub broken: bool,
    /// Threads that run its code or are about to
    pub threads: u32,
    /// The card cannot reach memory any more, now and after the next start.
    pub quiet: bool,
    /// It was reset, so it knows no address any more.
    pub reset: bool,
}
impl Rest {
    /// Nothing can run in the image any more.
    pub fn nothing(&self) -> bool {
        // A driver that was cut off has unloaded nothing. Without a thread and with its card
        // reset, its code is not reached any more either.
        self.threads == 0 && self.quiet && (self.reset || self.unloaded && !self.broken)
    }
}

pub struct Places(Vec<Place>);

impl Places {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
    /// A place for the image. `reserve` gives a new address. True: it is an old one.
    pub fn take(
        &mut self, card: Card, hash: &Hash, bytes: usize, reserve: impl FnOnce() -> Option<u64>,
    ) -> Result<(u64, bool), Refused> {
        if self.left(card) >= MOST_LEFT && self.bytes_left(card) > SMALL {
            return Err(Refused::Left);
        }
        let fits = |p: &&mut Place| p.state == State::Free && p.card == card && p.hash == *hash && p.bytes == bytes;
        if let Some(p) = self.0.iter_mut().find(fits) {
            p.state = State::Used;
            return Ok((p.at, true));
        }
        let at = reserve().ok_or(Refused::Full)?;
        self.0.push(Place { card, hash: *hash, at, bytes, state: State::Used });
        Ok((at, false))
    }
    /// The driver at this address has ended. Its size if the memory can go: the caller
    /// takes it away and only then calls `free`. Until then, and otherwise, the place
    /// counts as one that stays.
    pub fn end(&mut self, at: u64, rest: &Rest) -> Option<usize> {
        let p = self.0.iter_mut().find(|p| p.at == at && p.state == State::Used)?;
        p.state = State::Left;
        rest.nothing().then_some(p.bytes)
    }
    /// The memory there is gone.
    pub fn free(&mut self, at: u64) {
        if let Some(p) = self.0.iter_mut().find(|p| p.at == at && p.state == State::Left) {
            p.state = State::Free;
        }
    }
    fn bytes_left(&self, card: Card) -> usize {
        self.0.iter().filter(|p| p.card == card && p.state == State::Left).map(|p| p.bytes).sum()
    }
    /// How many images of this card stayed behind
    pub fn left(&self, card: Card) -> usize {
        self.0.iter().filter(|p| p.card == card && p.state == State::Left).count()
    }
}
