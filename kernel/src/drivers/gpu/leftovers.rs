//! Memory on the card that ended programs still had.
//!
//! The host of a virtual card needs milliseconds to take back one block and
//! answers nobody meanwhile. A game has hundreds of them. So a thread of its
//! own takes back some of them, lets go of the card and goes on after a pause.
//! It should not take longer than needed: the more blocks the host has, the
//! longer it needs for each new one.
use super::{access, Ordering};
use crate::arch::hal;
use crate::task::scheduler;
use core::sync::atomic::AtomicBool;

static WORK: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Called without the GPU lock. If no thread can start, the next program that
/// needs a place in the window or that ends takes care of the rest.
pub(super) fn start() {
    WORK.store(true, Ordering::SeqCst);
    if !RUNNING.swap(true, Ordering::SeqCst) && scheduler::spawn_worker(worker, 50, "gpu_leftovers") == 0 {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

extern "C" fn worker() {
    loop {
        while WORK.swap(false, Ordering::SeqCst) {
            while some() {
                // Whoever waits for the card looks again after one tick.
                scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(2));
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        // Another program may have ended just before that.
        if !WORK.load(Ordering::SeqCst) || RUNNING.swap(true, Ordering::SeqCst) {
            break;
        }
    }
    scheduler::exit_current(0);
}

/// Take back some blocks. Returns whether there may be more.
fn some() -> bool {
    [false, true].into_iter().any(|secondary| access(Some(secondary), false, |g| g.release_leftovers()) == Some(true))
}
