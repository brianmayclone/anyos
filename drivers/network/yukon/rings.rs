//! The rings of the Yukon 2. A report names received frames and how far the
//! chip has sent.
use super::{chip::{Places, RX_BAD, RX_GOOD}, registers::{RECEIVE, SEND}};
use crate::drivers::network::{bus::Bus, dma::{Area, Ring}};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

const RX: usize = 128;
const TX: usize = 128;
/// Two entries for each frame: the upper half of its address, then the rest
const ENTRIES: usize = 256;
/// Three for each frame would still fit.
const REPORTS: usize = 512;
// A page for each ring. The chip wants none to cross one.
const RX_RING: usize = 0;
const TX_RING: usize = 0x1000;
const REPORT: usize = 0x2000;
pub const PAGES: usize = 3;
/// A multiple of 8
const SIZE: u32 = 1536;

const OWNER: u32 = 1 << 31;
const HIGH: u32 = OWNER | 0x21 << 24;
const FRAME: u32 = OWNER | 0x41 << 24;
const LAST: u32 = 1 << 23;
const RECEIVED: u32 = 0x60;
const SENT: u32 = 0x68;

pub struct Rings {
    area: Area,
    rx: Ring<u64, RX>,
    tx: Ring<u64, TX>,
    /// The state of received frames may be wrong.
    unsure: bool,
    /// Frames, not entries
    taken: usize,
    next: usize,
    sent: usize,
    report: usize,
}

impl Rings {
    pub fn new(area: Area, unsure: bool) -> Option<Self> {
        let (rx, tx) = (Ring::allocate()?, Ring::allocate()?);
        let mut rings = Self { area, rx, tx, unsure, taken: 0, next: 0, sent: 0, report: 0 };
        rings.clear();
        Some(rings)
    }

    pub fn places(&self) -> Places {
        let at = |offset: usize, entries: usize| (self.area.dma() + offset as u64, entries as u16 - 1);
        Places { receive: at(RX_RING, ENTRIES), send: at(TX_RING, ENTRIES), report: at(REPORT, REPORTS) }
    }

    fn write(&self, at: usize, low: u32, high: u32) {
        unsafe {
            self.area.word(at).write_volatile(low);
            // The owner is in this half.
            fence(Ordering::Release);
            self.area.word(at + 4).write_volatile(high);
        }
    }
    fn offer(&self, ring: usize, frame: usize, address: u64, length: u32) {
        let at = ring + frame * 16;
        self.write(at, (address >> 32) as u32, HIGH);
        self.write(at + 8, address as u32, FRAME | length);
    }

    /// All buffers free, nothing to send. The chip must be stopped.
    pub fn clear(&mut self) {
        for at in (0..PAGES * 4096).step_by(4) {
            unsafe { self.area.word(at).write_volatile(0) }
        }
        for i in 0..RX {
            self.offer(RX_RING, i, self.rx.buffer_address(i), SIZE);
        }
        (self.taken, self.next, self.sent, self.report) = (0, 0, 0, 0);
        fence(Ordering::SeqCst);
    }

    /// Hand the buffers to the chip, which has been started. One stays here,
    /// or a full ring would look like an empty one.
    pub fn open<B: Bus>(&self, bus: &mut B) {
        bus.write16(RECEIVE.put(), ((self.taken + RX - 1) % RX * 2) as u16);
    }

    /// Changes with each frame that arrives
    pub fn taken(&self) -> usize {
        self.taken
    }

    /// The oldest frame that has not been sent
    pub fn oldest(&self) -> Option<usize> {
        (self.sent != self.next).then_some(self.sent)
    }

    pub fn transmit<B: Bus>(&mut self, bus: &mut B, data: &[u8]) -> bool {
        let next = (self.next + 1) % TX;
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
        let address = self.tx.buffer_address(self.next);
        self.offer(TX_RING, self.next, address, LAST | data.len() as u32);
        fence(Ordering::SeqCst);
        self.next = next;
        bus.write16(SEND.put(), (next * 2) as u16);
        true
    }

    fn good(&self, state: u32, length: usize) -> bool {
        let same = (state >> 16) as usize == length;
        (14..=1518).contains(&length)
            && (self.unsure && !same || same && state & (RX_BAD | RX_GOOD) == RX_GOOD)
    }

    pub fn receive<B: Bus>(&mut self, bus: &mut B, out: &mut Vec<Vec<u8>>) {
        let before = self.taken;
        // Not more than once around, so a chip gone wild cannot hold us.
        for _ in 0..REPORTS {
            let at = REPORT + self.report * 8;
            let head = unsafe { self.area.word(at + 4).read_volatile() };
            if head & OWNER == 0 {
                break;
            }
            fence(Ordering::Acquire);
            let state = unsafe { self.area.word(at).read_volatile() };
            unsafe { self.area.word(at + 4).write_volatile(0) };
            self.report = (self.report + 1) % REPORTS;
            match head >> 24 & 0x7f {
                RECEIVED => {
                    let length = (head & 0xffff) as usize;
                    if self.good(state, length) {
                        unsafe { self.rx.receive(self.taken, length, out) };
                    }
                    self.offer(RX_RING, self.taken, self.rx.buffer_address(self.taken), SIZE);
                    self.taken = (self.taken + 1) % RX;
                }
                // Entries, so it may be between the two of a frame.
                SENT => {
                    let sent = (state & 0xfff) as usize / 2;
                    let waiting = (self.next + TX - self.sent) % TX;
                    if sent < TX && (sent + TX - self.sent) % TX <= waiting {
                        self.sent = sent;
                    }
                }
                _ => {}
            }
        }
        if self.taken != before {
            fence(Ordering::SeqCst);
            self.open(bus);
        }
    }
}
