//! Duplex single-producer queues for a Win64 Mesa vtest screen.
//! The producer advances head after copying. The consumer advances tail
//! after reading. Counters wrap after 4 GiB, independently of ring size.
use core::sync::atomic::{AtomicU32, AtomicU8};

pub const SIZE: usize = 1 << 20;
pub const READY: u32 = 2;
pub const CLOSED: u32 = 1;

#[repr(C)]
pub struct Ring {
    pub head: AtomicU32,
    pub tail: AtomicU32,
    pub bytes: [AtomicU8; SIZE],
}

#[repr(C)]
pub struct Transport {
    pub status: AtomicU32,
    pub requests: Ring,
    pub replies: Ring,
}
