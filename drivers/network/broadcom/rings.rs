//! The rings of the Broadcom chips. Received frames come back in a ring of
//! their own that names the buffer. A small report holds the positions.
use super::{chip::Places, registers::{BOX_FREE, BOX_SEND, BOX_TAKEN}};
use crate::drivers::network::{bus::Bus, dma::{Area, Ring}};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

/// Entries in the rings for free buffers and for sending
const ENTRIES: usize = 512;
const RX: usize = 256;
const TX: usize = 128;
const FREE: usize = 0;
const RETURNED: usize = 0x4000;
const SEND: usize = 0xc000;
const REPORT: usize = 0xe000;
pub const PAGES: usize = 16;
const SIZE: u32 = 1536;
const LAST: u32 = 1 << 2;
const BAD: u32 = 1 << 10;

pub struct Rings {
    pub area: Area,
    rx: Ring<u64, RX>,
    tx: Ring<u64, TX>,
    /// Entries in the ring of received frames
    returned: usize,
    taken: usize,
    free: usize,
    next: usize,
}

fn read(area: &Area, at: usize) -> u32 {
    unsafe { area.word(at).read_volatile() }
}
fn write(area: &Area, at: usize, values: &[u32]) {
    for (i, value) in values.iter().enumerate() {
        unsafe { area.word(at + i * 4).write_volatile(*value) }
    }
}

impl Rings {
    pub fn new(area: Area, returned: usize) -> Option<Self> {
        let (rx, tx) = (Ring::allocate()?, Ring::allocate()?);
        let mut rings = Self { area, rx, tx, returned, taken: 0, free: 0, next: 0 };
        rings.clear();
        Some(rings)
    }

    pub fn places(&self) -> Places {
        let at = |offset: usize| self.area.dma() + offset as u64;
        Places { free: at(FREE), returned: at(RETURNED), send: at(SEND), report: at(REPORT) }
    }

    /// All buffers free, nothing to send. The chip must be stopped.
    pub fn clear(&mut self) {
        for at in (0..PAGES * 4096).step_by(4) {
            write(&self.area, at, &[0]);
        }
        for i in 0..ENTRIES {
            // Fewer buffers than entries: only as many are handed out.
            let address = self.rx.buffer_address(i % RX);
            let place = [(address >> 32) as u32, address as u32, (i as u32) << 16 | SIZE, LAST];
            write(&self.area, FREE + i * 32, &place);
        }
        (self.taken, self.free, self.next) = (0, 0, 0);
        fence(Ordering::SeqCst);
    }

    /// Hand the buffers to the chip, which has been started.
    pub fn open<B: Bus>(&mut self, bus: &mut B) {
        self.free = RX - 1;
        bus.write32(BOX_FREE, self.free as u32);
    }

    /// Number of the last report
    pub fn tag(&self) -> u32 {
        read(&self.area, REPORT + 4) & 0xff
    }
    /// Where the interrupt finds the report
    pub fn report(&self) -> u64 {
        self.area.word(REPORT) as u64
    }

    fn sent(&self) -> usize {
        (read(&self.area, REPORT + 16) >> 16) as usize % ENTRIES
    }
    /// The oldest frame that has not been sent
    pub fn oldest(&self) -> Option<usize> {
        let sent = self.sent();
        (sent != self.next).then_some(sent)
    }

    pub fn transmit<B: Bus>(&mut self, bus: &mut B, data: &[u8]) -> bool {
        let waiting = (self.next + ENTRIES - self.sent()) % ENTRIES;
        if data.is_empty() || data.len() > 1518 || waiting >= TX {
            return false;
        }
        fence(Ordering::Acquire);
        let buffer = self.next % TX;
        let mut short = [0; 60];
        let data = if data.len() < short.len() {
            short[..data.len()].copy_from_slice(data);
            &short
        } else {
            data
        };
        unsafe { self.tx.transmit(buffer, data) };
        let address = self.tx.buffer_address(buffer);
        let entry = [(address >> 32) as u32, address as u32, (data.len() as u32) << 16 | LAST, 0];
        write(&self.area, SEND + self.next * 16, &entry);
        fence(Ordering::SeqCst);
        self.next = (self.next + 1) % ENTRIES;
        bus.write32(BOX_SEND, self.next as u32);
        true
    }

    pub fn receive<B: Bus>(&mut self, bus: &mut B, out: &mut Vec<Vec<u8>>) {
        let end = (read(&self.area, REPORT + 16) & 0xffff) as usize;
        if end == self.taken || end >= self.returned {
            return;
        }
        fence(Ordering::Acquire);
        while self.taken != end {
            let at = RETURNED + self.taken * 32;
            let (place, state) = (read(&self.area, at + 8), read(&self.area, at + 12));
            // With the checksum of the frame
            let length = (place & 0xffff) as usize;
            if state & BAD == 0 && (18..=SIZE as usize).contains(&length) {
                let buffer = (place >> 16) as usize % RX;
                unsafe { self.rx.receive(buffer, length - 4, out) };
            }
            self.taken = (self.taken + 1) % self.returned;
            self.free = (self.free + 1) % ENTRIES;
        }
        fence(Ordering::SeqCst);
        bus.write32(BOX_TAKEN, self.taken as u32);
        bus.write32(BOX_FREE, self.free as u32);
    }
}
