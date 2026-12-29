//! Descriptor rings of the RTL8139C+.

use super::dma::Ring;
use crate::memory::physical::FrameAllocPolicy;
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

/// The chip starts over after 64, also without the mark for the end.
const COUNT: usize = 64;
pub(super) const RX_BUF_SIZE: usize = 2048;
const OWN: u32 = 1 << 31;
const EOR: u32 = 1 << 30;
const TX_FS: u32 = 1 << 29;
const TX_LS: u32 = 1 << 28;

#[repr(C)]
struct Descriptor {
    opts1: u32,
    opts2: u32,
    address: u64,
}

fn ring_end(index: usize) -> u32 {
    if index == COUNT - 1 {
        EOR
    } else {
        0
    }
}

pub(super) struct Rings {
    rx: Ring<Descriptor, COUNT>,
    tx: Ring<Descriptor, COUNT>,
    rx_next: usize,
    tx_next: usize,
}

impl Rings {
    pub fn allocate() -> Option<Self> {
        Self::allocate_with(FrameAllocPolicy::Any)
    }

    pub fn allocate_with(policy: FrameAllocPolicy) -> Option<Self> {
        let rx = Ring::<Descriptor, COUNT>::allocate_with(policy)?;
        let tx = Ring::<Descriptor, COUNT>::allocate_with(policy)?;
        for i in 0..COUNT {
            unsafe {
                rx.descriptor(i).write(Descriptor {
                    opts1: OWN | ring_end(i) | RX_BUF_SIZE as u32,
                    opts2: 0,
                    address: rx.buffer_address(i),
                });
                tx.descriptor(i).write(Descriptor {
                    opts1: ring_end(i),
                    opts2: 0,
                    address: tx.buffer_address(i),
                });
            }
        }
        fence(Ordering::Release);
        Some(Self {
            rx,
            tx,
            rx_next: 0,
            tx_next: 0,
        })
    }

    pub fn bases(&self) -> (u64, u64) {
        (self.rx.dma_base(), self.tx.dma_base())
    }

    pub fn transmit(&mut self, data: &[u8]) -> bool {
        if data.is_empty() || data.len() > 1536 {
            return false;
        }
        let index = self.tx_next;
        let desc = self.tx.descriptor(index);
        unsafe {
            if (&raw const (*desc).opts1).read_volatile() & OWN != 0 {
                return false;
            }
            fence(Ordering::Acquire);
            self.tx.transmit(index, data);
            (&raw mut (*desc).opts2).write_volatile(0);
            fence(Ordering::Release);
            (&raw mut (*desc).opts1)
                .write_volatile(OWN | TX_FS | TX_LS | ring_end(index) | data.len() as u32);
        }
        self.tx_next = (index + 1) % COUNT;
        true
    }

    pub fn poll(&mut self, out: &mut Vec<Vec<u8>>) {
        self.poll_with(out, |status| Some((status & 0x3fff) as usize));
    }

    pub fn poll_with(&mut self, out: &mut Vec<Vec<u8>>, frame_len: fn(u32) -> Option<usize>) {
        // Bound time in the driver lock even if hardware laps us under load.
        for _ in 0..COUNT {
            let index = self.rx_next;
            let desc = self.rx.descriptor(index);
            unsafe {
                let opts = (&raw const (*desc).opts1).read_volatile();
                if opts & OWN != 0 {
                    break;
                }
                fence(Ordering::Acquire);
                if let Some(len) = frame_len(opts).filter(|n| *n <= RX_BUF_SIZE) {
                    self.rx.receive(index, len, out);
                }
                (&raw mut (*desc).opts2).write_volatile(0);
                fence(Ordering::Release);
                (&raw mut (*desc).opts1).write_volatile(OWN | ring_end(index) | RX_BUF_SIZE as u32);
            }
            self.rx_next = (index + 1) % COUNT;
        }
    }
}
