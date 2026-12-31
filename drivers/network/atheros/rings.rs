use super::{super::dma::Ring, chip::Bases};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

pub(super) const COUNT: usize = 128;
/// The page with the receive buffers' addresses also has the list of
/// received frames: the chip takes one upper half for both.
const DONE: usize = 2048;
const VALID: u32 = 1 << 31;
/// Checksum, alignment, cut off, too short
const DAMAGED: u32 = 1 << 21 | 1 << 22 | 1 << 23 | 1 << 24;
const WHOLE: u32 = 1 << 31;

pub(super) struct Rings {
    rx: Ring<[u32; 8], COUNT>,
    tx: Ring<[u32; 4], COUNT>,
    /// Next entry in the list of received frames
    rx_next: usize,
    /// Last buffer the chip may fill
    rx_free: usize,
    tx_next: usize,
    tx_done: usize,
}

impl Rings {
    pub fn allocate() -> Option<Self> {
        let mut rings =
            Self { rx: Ring::allocate()?, tx: Ring::allocate()?, rx_next: 0, rx_free: 0, tx_next: 0, tx_done: 0 };
        rings.rewind();
        Some(rings)
    }

    /// Back to the start. The chip must be stopped.
    pub fn rewind(&mut self) {
        (self.rx_next, self.rx_free, self.tx_next, self.tx_done) = (0, COUNT - 1, 0, 0);
        for i in 0..COUNT {
            unsafe {
                self.rx.descriptor(0).cast::<u64>().add(i).write_volatile(self.rx.buffer_address(i));
                self.done(i, 3).write_volatile(0);
                self.tx.descriptor(i).write_volatile([0; 4]);
            }
        }
        fence(Ordering::SeqCst);
    }

    pub fn bases(&self) -> Bases {
        let rx = self.rx.dma_base();
        Bases { rx, done: rx + DONE as u64, tx: self.tx.dma_base(), count: COUNT as u32 }
    }

    fn done(&self, index: usize, word: usize) -> *mut u32 {
        self.rx.descriptor(0).cast::<u8>().wrapping_add(DONE + index * 16 + word * 4).cast()
    }

    /// Queue a frame. `done` asks the chip how far it is. The result is the
    /// new end of the queue for the chip.
    pub fn transmit(&mut self, data: &[u8], done: impl FnOnce() -> u16) -> Option<u16> {
        if data.is_empty() || data.len() > 1514 {
            return None;
        }
        let index = self.tx_next;
        let next = (index + 1) % COUNT;
        if next == self.tx_done {
            self.tx_done = usize::from(done()) % COUNT;
            if next == self.tx_done {
                return None;
            }
            fence(Ordering::Acquire);
        }
        unsafe {
            self.tx.transmit(index, data);
            let address = self.tx.buffer_address(index);
            let entry = [data.len() as u32, WHOLE, address as u32, (address >> 32) as u32];
            self.tx.descriptor(index).write_volatile(entry);
        }
        fence(Ordering::SeqCst);
        self.tx_next = next;
        Some(next as u16)
    }

    /// Entry of the oldest frame that is not sent yet, if the chip is at `done`
    pub fn oldest(&self, done: u16) -> Option<usize> {
        let done = usize::from(done) % COUNT;
        (done != self.tx_next).then_some(done)
    }

    /// Take received frames. The result is the new last free buffer for the
    /// chip, or an error if the list makes no sense.
    pub fn poll(&mut self, out: &mut Vec<Vec<u8>>) -> Result<Option<u16>, ()> {
        let mut taken = 0;
        // Bound time in the driver lock even if hardware laps us under load.
        while taken < COUNT {
            let status = unsafe { self.done(self.rx_next, 3).read_volatile() };
            if status & VALID == 0 {
                break;
            }
            fence(Ordering::Acquire);
            let info = unsafe { self.done(self.rx_next, 0).read_volatile() };
            let (buffers, index) = ((info >> 16 & 0xf) as usize, (info >> 20) as usize);
            if buffers == 0 || index >= COUNT {
                return Err(());
            }
            let length = (status & 0x3fff) as usize;
            if buffers == 1 && status & DAMAGED == 0 && (18..=1536).contains(&length) {
                unsafe { self.rx.receive(index, length - 4, out) };
            }
            unsafe { self.done(self.rx_next, 3).write_volatile(0) };
            self.rx_next = (self.rx_next + 1) % COUNT;
            taken += buffers;
        }
        if taken == 0 {
            return Ok(None);
        }
        fence(Ordering::SeqCst);
        self.rx_free = (self.rx_free + taken) % COUNT;
        Ok(Some(self.rx_free as u16))
    }
}
