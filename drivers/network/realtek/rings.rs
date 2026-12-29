use super::{super::dma::Ring, layout::*};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

const COUNT: usize = 128;
pub(super) const BUFFER: usize = 2048;
/// Shorter frames are not allowed on the wire and not every chip fills them up.
const SHORTEST: usize = 60;

/// One page of entries for each direction. An entry takes 16 or 32 bytes.
pub(super) struct Rings {
    layout: Layout,
    rx: Ring<[u32; 8], COUNT>,
    tx: Ring<[u32; 8], COUNT>,
    rx_next: usize,
    tx_next: usize,
}

fn last(index: usize) -> u32 {
    if index == COUNT - 1 {
        LAST_ENTRY
    } else {
        0
    }
}

impl Rings {
    pub fn allocate(layout: Layout) -> Option<Self> {
        let mut rings = Self { layout, rx: Ring::allocate()?, tx: Ring::allocate()?, rx_next: 0, tx_next: 0 };
        rings.clear();
        Some(rings)
    }

    /// Begin at the first entry, without frames. The chip must be stopped.
    pub fn clear(&mut self) {
        (self.rx_next, self.tx_next) = (0, 0);
        for i in 0..COUNT {
            unsafe {
                self.arm(i);
                self.tx_field(i, TX_ADDRESS).cast::<u64>().write_volatile(self.tx.buffer_address(i));
                self.tx_field(i, 0).write_volatile(last(i));
            }
        }
        fence(Ordering::SeqCst);
    }

    pub fn bases(&self) -> (u64, u64) {
        (self.rx.dma_base(), self.tx.dma_base())
    }

    fn rx_field(&self, index: usize, offset: usize) -> *mut u32 {
        (self.rx.descriptor(0).cast::<u8>()).wrapping_add(index * self.layout.rx_size + offset).cast()
    }
    fn tx_field(&self, index: usize, offset: usize) -> *mut u32 {
        (self.tx.descriptor(0).cast::<u8>()).wrapping_add(index * self.layout.tx_size + offset).cast()
    }

    /// Give a receive entry to the chip. Some generations overwrite the address.
    unsafe fn arm(&self, index: usize) {
        self.rx_field(index, self.layout.rx_address)
            .cast::<u64>()
            .write_volatile(self.rx.buffer_address(index));
        fence(Ordering::Release);
        self.rx_field(index, self.layout.rx_status)
            .write_volatile(OWN | last(index) | BUFFER as u32);
    }

    /// Received frames that nobody has fetched, and frames not sent yet
    pub fn waiting(&self) -> (u32, u32) {
        let count = |entry: &dyn Fn(usize) -> *mut u32, owned: bool| {
            let mine = |i: &usize| (unsafe { entry(*i).read_volatile() } & OWN != 0) == owned;
            (0..COUNT).filter(mine).count() as u32
        };
        (count(&|i| self.rx_field(i, self.layout.rx_status), false), count(&|i| self.tx_field(i, 0), true))
    }

    /// The chip has not taken the newest frame yet.
    pub fn unsent(&self) -> bool {
        let newest = (self.tx_next + COUNT - 1) % COUNT;
        unsafe { self.tx_field(newest, 0).read_volatile() & OWN != 0 }
    }

    /// Entry of the oldest frame that the chip has not sent yet
    pub fn oldest(&self) -> Option<usize> {
        (self.tx_next..self.tx_next + COUNT)
            .map(|i| i % COUNT)
            .find(|i| unsafe { self.tx_field(*i, 0).read_volatile() } & OWN != 0)
    }

    pub fn transmit(&mut self, data: &[u8]) -> bool {
        if data.is_empty() || data.len() > 1536 {
            return false;
        }
        let index = self.tx_next;
        unsafe {
            let status = self.tx_field(index, 0);
            if status.read_volatile() & OWN != 0 {
                return false;
            }
            fence(Ordering::Acquire);
            self.tx.transmit(index, data);
            let length = data.len().max(SHORTEST);
            self.tx.buffer_ptr(index).add(data.len()).write_bytes(0, length - data.len());
            self.tx_field(index, 4).write_volatile(0);
            fence(Ordering::Release);
            status.write_volatile(OWN | TX_WHOLE | last(index) | length as u32);
        }
        fence(Ordering::SeqCst);
        self.tx_next = (index + 1) % COUNT;
        true
    }

    pub fn poll(&mut self, out: &mut Vec<Vec<u8>>) {
        // Bound time in the driver lock even if hardware laps us under load.
        for _ in 0..COUNT {
            let index = self.rx_next;
            unsafe {
                let status = self.rx_field(index, self.layout.rx_status).read_volatile();
                if status & OWN != 0 {
                    break;
                }
                fence(Ordering::Acquire);
                if let Some(length) = self.layout.frame(status).filter(|n| *n <= BUFFER) {
                    self.rx.receive(index, length, out);
                }
                self.arm(index);
            }
            self.rx_next = (index + 1) % COUNT;
        }
    }
}
