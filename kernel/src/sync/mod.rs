//! Synchronization primitives for the kernel.
//!
//! Provides an IRQ-safe [`spinlock::Spinlock`], a sleeping [`mutex::Mutex`],
//! a counting [`semaphore::Semaphore`] and a [`role::Role`] that outlives the
//! thread that has it.

pub mod mutex;
pub mod role;
pub mod semaphore;
pub mod spinlock;
