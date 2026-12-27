//! Readers of the tables that do not take the lock.
//!
//! A page fault may read the tables while its own processor holds the lock,
//! so readers cannot wait for it. Instead every processor says that it reads,
//! and a table is released only after all of them have finished.

use super::*;
use crate::arch::hal;
use core::sync::atomic::fence;

const IDLE: AtomicBool = AtomicBool::new(false);
static READING: [AtomicBool; hal::MAX_CPUS] = [IDLE; hal::MAX_CPUS];

/// Read tables. They stay until this returns. `f` must be short and not wait.
pub(super) fn reading<R>(f: impl FnOnce() -> R) -> R {
    let saved = hal::save_and_disable_interrupts();
    let mine = &READING[hal::cpu_id()];
    // Inside another reader, that one says when it is over.
    let outer = mine.swap(true, Ordering::Relaxed);
    // Either `wait_for_all` sees this reader, or it sees the tables as they
    // are after the release.
    fence(Ordering::SeqCst);
    let result = f();
    mine.store(outer, Ordering::Release);
    hal::restore_interrupt_state(saved);
    result
}

/// Wait until nobody reads a table that was taken out before.
pub(super) fn wait_for_all() {
    fence(Ordering::SeqCst);
    for reader in &READING {
        while reader.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }
}
