//! A fault of a program found no free frame. Programs that ended just before
//! may still hold a lot: the reaper releases their address spaces later. The
//! program waits for that and runs its instruction again (#2447).

use core::sync::atomic::{AtomicU32, Ordering};

/// Threads whose allocation found no frame since their fault began. If two
/// threads share a place, one of them may not wait, but none waits for the other.
static MISSED: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];

/// The allocator had no frame for this thread.
pub(super) fn missed() {
    note(crate::task::scheduler::current_tid());
}

pub(crate) fn note(tid: u32) {
    if tid != 0 {
        MISSED[tid as usize % MISSED.len()].store(tid, Ordering::Relaxed);
    }
}

/// Whether an allocation of this thread failed since the last call
pub(crate) fn take(tid: u32) -> bool {
    let place = &MISSED[tid as usize % MISSED.len()];
    // Every fault asks, so only read as long as nothing is missing.
    tid != 0 && place.load(Ordering::Relaxed) == tid
        && place.compare_exchange(tid, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Next {
    TryAgain,
    /// Try again, but do not wait a second time.
    LastTry,
    Wait,
    GiveUp,
}

/// Some frames more than one fault needs, or the next one waits again.
const FAULT: usize = 256;
/// A copy of a program needs page tables at once and its own pages soon.
const FORK: usize = 4096;

/// What to do with `free` frames out of the `wanted` ones after `ms` of waiting.
/// `quiet` is the time since an ended program still held memory. A fault gives
/// others time to end, a fork can also do with less memory.
pub(crate) fn next(free: usize, wanted: usize, ms: u32, quiet: u32) -> Next {
    match () {
        () if free >= wanted => Next::TryAgain,
        () if ms >= 2000 || quiet >= if wanted > FAULT { 10 } else { 100 } => Next::GiveUp,
        () => Next::Wait,
    }
}

/// What a fault does after its wait. A single page needs far less than `FAULT`
/// frames, so any frame at all is worth one last try.
pub(crate) fn after_wait(enough: bool, free: usize) -> Next {
    match () {
        () if enough => Next::TryAgain,
        () if free != 0 => Next::LastTry,
        () => Next::GiveUp,
    }
}

/// For faults in user mode, with interrupts on and no lock held: a thread that
/// has to end does not return.
#[cfg(target_arch = "x86_64")]
pub(crate) fn wait() -> Next {
    let enough = wait_for(FAULT);
    crate::task::scheduler::stop_retired_user_thread();
    after_wait(enough, super::physical::free_frame_count())
}

/// Before a fork, with no lock held. Many short copies in a row otherwise use
/// up all memory before the reaper has released the first ones.
#[cfg(target_arch = "x86_64")]
pub(crate) fn before_fork() {
    if super::physical::free_frame_count() < FORK && crate::task::scheduler::deferred::ended_spaces() != 0 {
        wait_for(FORK);
    }
}

#[cfg(target_arch = "x86_64")]
fn wait_for(wanted: usize) -> bool {
    use crate::{arch::hal, task::scheduler};
    let hz = hal::timer_frequency_hz().max(1) as u32;
    let start = hal::timer_current_ticks();
    let ended = scheduler::deferred::ended_spaces();
    let mut busy = start;
    loop {
        let now = hal::timer_current_ticks();
        if scheduler::deferred::ended_spaces() != 0 {
            busy = now;
        }
        let ms = |since: u32| (u64::from(now.wrapping_sub(since)) * 1000 / u64::from(hz)) as u32;
        let free = super::physical::free_frame_count();
        let next = next(free, wanted, ms(start), ms(busy));
        if next != Next::Wait || scheduler::user_retirement_requested() {
            crate::serial_verbose_println!(
                "memory: T{} waited {} ms, {} ended programs held memory, now {}, {} KiB free",
                scheduler::current_tid(), ms(start), ended, scheduler::deferred::ended_spaces(), free * 4
            );
            return next == Next::TryAgain;
        }
        scheduler::sleep_until(now.wrapping_add((hz / 200).max(1)));
    }
}
