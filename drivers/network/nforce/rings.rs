//! The rings of the nForce chips. An entry is the upper and lower half of the
//! address, a tag, then length and state.
use super::{chip::Places, registers::{FORMAT, KICK, MOVER}};
use crate::drivers::network::{bus::Bus, dma::Ring};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

const N: usize = 128;
/// A whole frame with room for a tag
const SIZE: u32 = 1564;

/// The entry belongs to the chip.
const OWNER: u32 = 1 << 31;
/// Last part of a frame to send. In a received one: the state is valid.
const WHOLE: u32 = 1 << 29;
const ERROR: u32 = 1 << 30;
const ERRORS: u32 = 0x01fc_0000;
/// The length does not match the one in the frame.
const ODD_LENGTH: u32 = 1 << 21;
const FRAMING: u32 = 1 << 24;
const ONE_LESS: u32 = 1 << 25;

type Entry = [u32; 4];

pub struct Rings {
    rx: Ring<Entry, N>,
    tx: Ring<Entry, N>,
    /// Most frames the chip may have at once
    limit: usize,
    taken: usize,
    /// Next free entry, first one the chip does not have, oldest it has
    next: usize,
    given: usize,
    sent: usize,
}

fn put(ring: &Ring<Entry, N>, i: usize, state: u32) {
    let address = ring.buffer_address(i);
    let entry = ring.descriptor(i) as *mut u32;
    unsafe {
        entry.write_volatile((address >> 32) as u32);
        entry.add(1).write_volatile(address as u32);
        entry.add(2).write_volatile(0);
        fence(Ordering::Release);
        entry.add(3).write_volatile(state);
    }
}
fn state(ring: &Ring<Entry, N>, i: usize) -> u32 {
    let state = unsafe { (ring.descriptor(i) as *const u32).add(3).read_volatile() };
    fence(Ordering::Acquire);
    state
}

impl Rings {
    pub fn new(limit: usize) -> Option<Self> {
        let (rx, tx) = (Ring::allocate()?, Ring::allocate()?);
        let mut rings = Self { rx, tx, limit, taken: 0, next: 0, given: 0, sent: 0 };
        rings.clear();
        Some(rings)
    }
    pub fn places(&self) -> Places {
        Places { receive: self.rx.dma_base(), send: self.tx.dma_base(), entries: N as u32, buffer: SIZE }
    }

    /// All buffers free, nothing to send. The chip must be stopped.
    pub fn clear(&mut self) {
        for i in 0..N {
            put(&self.rx, i, OWNER | SIZE);
            put(&self.tx, i, 0);
        }
        (self.taken, self.next, self.given, self.sent) = (0, 0, 0, 0);
        fence(Ordering::SeqCst);
    }

    /// The oldest frame that has not been sent
    pub fn oldest(&self) -> Option<usize> {
        (self.sent != self.next).then_some(self.sent)
    }

    /// Take back what was sent, and give the chip what has waited.
    fn move_on<B: Bus>(&mut self, bus: &mut B) {
        while self.sent != self.given && state(&self.tx, self.sent) & OWNER == 0 {
            self.sent = (self.sent + 1) % N;
        }
        let mut new = false;
        while self.given != self.next && (self.given + N - self.sent) % N < self.limit {
            let waiting = state(&self.tx, self.given);
            put(&self.tx, self.given, waiting | OWNER);
            self.given = (self.given + 1) % N;
            new = true;
        }
        if new {
            fence(Ordering::SeqCst);
            bus.write32(MOVER, FORMAT | KICK);
        }
    }

    pub fn transmit<B: Bus>(&mut self, bus: &mut B, data: &[u8]) -> bool {
        self.move_on(bus);
        let next = (self.next + 1) % N;
        if data.is_empty() || data.len() > 1518 || next == self.sent {
            return false;
        }
        let mut short = [0; 60];
        let data = if data.len() < short.len() {
            short[..data.len()].copy_from_slice(data);
            &short
        } else {
            data
        };
        unsafe { self.tx.transmit(self.next, data) };
        put(&self.tx, self.next, WHOLE | (data.len() - 1) as u32);
        self.next = next;
        self.move_on(bus);
        true
    }

    fn length(&self, state: u32) -> Option<usize> {
        let length = (state & 0x3fff) as usize;
        if state & WHOLE == 0 || !(14..=1518).contains(&length) {
            return None;
        }
        match state & ERRORS {
            _ if state & ERROR == 0 => Some(length),
            FRAMING => Some(length - usize::from(state & ONE_LESS != 0)),
            ODD_LENGTH => {
                // Not an error where the frame names a protocol instead.
                let name = unsafe { (self.rx.buffer_ptr(self.taken).add(12) as *const [u8; 2]).read_volatile() };
                (u16::from_be_bytes(name) > 1500).then_some(length)
            }
            _ => None,
        }
    }

    pub fn receive<B: Bus>(&mut self, bus: &mut B, out: &mut Vec<Vec<u8>>) {
        // Not more than once around, so a chip gone wild cannot hold us.
        for _ in 0..N {
            let state = state(&self.rx, self.taken);
            if state & OWNER != 0 {
                break;
            }
            if let Some(length) = self.length(state) {
                unsafe { self.rx.receive(self.taken, length, out) };
            }
            put(&self.rx, self.taken, OWNER | SIZE);
            self.taken = (self.taken + 1) % N;
        }
        self.move_on(bus);
    }
}
