//! The rings of the AQtion chips. An entry has 16 bytes. The chip writes what
//! it received over the address of the buffer.
use super::{
    super::{bus::Bus, dma::Ring},
    chip::{Bases, RX_BUFFER_KIB},
    registers::{PLACE, RX_TAIL, TX_HEAD, TX_TAIL},
};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

pub const RX: usize = 256;
pub const TX: usize = 128;
const BUFFER: usize = RX_BUFFER_KIB as usize * 1024;

// In the first word of a received entry
const NOT_STORED: u32 = 1 << 12;
// In the third, with the length above
const DONE: u32 = 1;
const LAST: u32 = 1 << 1;
const DAMAGED: u32 = 1 << 2;

/// A frame in one buffer: with checksum of the frame, end, and a report
const SEND: u32 = 1 | 1 << 21 | 1 << 23 | 1 << 27;

pub struct Rings {
    rx: Ring<[u32; 4], RX>,
    tx: Ring<[u32; 4], TX>,
    rx_next: usize,
    /// The frame began in an earlier buffer, and is too long for us.
    rx_long: bool,
    tx_next: usize,
    tx_done: usize,
}

impl Rings {
    pub fn allocate() -> Option<Self> {
        let (rx, tx) = (Ring::allocate()?, Ring::allocate()?);
        let mut rings = Self { rx, tx, rx_next: 0, rx_long: false, tx_next: 0, tx_done: 0 };
        rings.clear();
        Some(rings)
    }
    pub fn bases(&self) -> Bases {
        Bases { rx: self.rx.dma_base(), tx: self.tx.dma_base(), rx_count: RX as u32, tx_count: TX as u32 }
    }

    /// All buffers free, nothing to send. The chip must be stopped.
    pub fn clear(&mut self) {
        (0..RX).for_each(|i| self.free(i));
        (0..TX).for_each(|i| unsafe { self.tx.descriptor(i).write_volatile([0; 4]) });
        fence(Ordering::SeqCst);
    }
    fn free(&self, i: usize) {
        let address = self.rx.buffer_address(i);
        unsafe { self.rx.descriptor(i).write_volatile([address as u32, (address >> 32) as u32, 0, 0]) };
    }

    /// Give the chip the buffers from its place in the ring on. One stays
    /// here, or full would look like empty.
    pub fn begin<B: Bus>(&mut self, b: &mut B, rx: usize, tx: usize) {
        (self.rx_next, self.rx_long, self.tx_next, self.tx_done) = (rx % RX, false, tx % TX, tx % TX);
        self.offer(b);
    }
    fn offer<B: Bus>(&self, b: &mut B) {
        fence(Ordering::SeqCst);
        b.write32(RX_TAIL, ((self.rx_next + RX - 1) % RX) as u32);
    }

    fn reclaim<B: Bus>(&mut self, b: &B) {
        let head = (b.read32(TX_HEAD) & PLACE) as usize;
        // Only what was given to the chip can be done.
        if head < TX && (head + TX - self.tx_done) % TX <= (self.tx_next + TX - self.tx_done) % TX {
            self.tx_done = head;
            fence(Ordering::Acquire);
        }
    }

    pub fn transmit<B: Bus>(&mut self, b: &mut B, data: &[u8]) -> bool {
        let next = (self.tx_next + 1) % TX;
        if next == self.tx_done {
            self.reclaim(b);
        }
        if data.is_empty() || data.len() > 1518 || next == self.tx_done {
            return false;
        }
        let mut short = [0; 60];
        let data = if data.len() < short.len() {
            short[..data.len()].copy_from_slice(data);
            &short
        } else {
            data
        };
        let (address, length) = (self.tx.buffer_address(self.tx_next), data.len() as u32);
        let entry = [address as u32, (address >> 32) as u32, SEND | length << 4, length << 14];
        unsafe {
            self.tx.transmit(self.tx_next, data);
            self.tx.descriptor(self.tx_next).write_volatile(entry);
        }
        self.tx_next = next;
        fence(Ordering::SeqCst);
        b.write32(TX_TAIL, next as u32);
        true
    }

    /// Entry of the oldest frame that is not sent yet
    pub fn oldest<B: Bus>(&mut self, b: &B) -> Option<usize> {
        self.reclaim(b);
        (self.tx_done != self.tx_next).then_some(self.tx_done)
    }

    pub fn poll<B: Bus>(&mut self, b: &mut B, out: &mut Vec<Vec<u8>>) {
        let mut taken = false;
        // Not more than once around, so a chip gone wild cannot hold us.
        for _ in 0..RX {
            let entry = self.rx.descriptor(self.rx_next).cast::<u32>();
            let state = unsafe { entry.add(2).read_volatile() };
            if state & DONE == 0 {
                break;
            }
            fence(Ordering::Acquire);
            let kind = unsafe { entry.read_volatile() };
            let length = (state >> 16) as usize;
            let whole = state & LAST != 0 && !self.rx_long;
            if whole && state & DAMAGED == 0 && kind & NOT_STORED == 0 && (14..=BUFFER).contains(&length) {
                unsafe { self.rx.receive(self.rx_next, length, out) };
            }
            self.rx_long = state & LAST == 0;
            self.free(self.rx_next);
            self.rx_next = (self.rx_next + 1) % RX;
            taken = true;
        }
        if taken {
            self.offer(b);
        }
    }
}
