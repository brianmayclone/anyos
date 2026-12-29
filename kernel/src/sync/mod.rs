//! Synchronization primitives for the kernel.
//!
//! Provides an IRQ-safe [`spinlock::Spinlock`], a sleeping [`mutex::Mutex`],
//! a counting [`semaphore::Semaphore`] and [`finish::finish`] for work that must
//! not stop in the middle.

pub mod finish;
pub mod mutex;
pub mod semaphore;
pub mod spinlock;
