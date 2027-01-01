//! From running programs to halted processors, without losing what they wrote.
//!
//! A write to a disk needs more than the thread that waits for it: a worker
//! takes it from a queue, and that worker belongs to a processor. So everything
//! reaches the disk while all processors still run. Once they are halted,
//! nothing may wait for a thread any more.
use crate::arch::hal;
use crate::drivers::storage;
use crate::fs::vfs;
use crate::task::scheduler;
use core::sync::atomic::{AtomicBool, Ordering};

/// Longest time without an answer of any disk. One request may take 30 s, and
/// `calm` may wait as long before a sync. Two minutes mean that nobody waits
/// for a disk any more, but for something that never comes. A slow one that
/// goes on is given all the time it needs.
const SILENCE_MS: u64 = 120_000;
/// For programs to leave their processors. Each does so at its next timer
/// interrupt, unless a call keeps them off.
const LEAVE_MS: u64 = 1000;

static REBOOT: AtomicBool = AtomicBool::new(false);

fn ticks(ms: u64) -> u32 {
    (ms * hal::timer_frequency_hz() / 1000).max(1) as u32
}
fn passed(start: u32, ms: u64) -> bool {
    hal::timer_current_ticks().wrapping_sub(start) >= ticks(ms)
}
fn pause(ms: u64) {
    scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(ticks(ms)));
}

/// The computer goes off or restarts even if the last writes never end.
pub(super) fn limit(reboot: bool) {
    REBOOT.store(reboot, Ordering::Relaxed);
    if scheduler::spawn(watch, 100, "last_sync") == 0 {
        crate::serial_println!("kernel: nobody watches the last writes");
    }
}

extern "C" fn watch() {
    let mut seen = storage::answers();
    let mut since = hal::timer_current_ticks();
    while !passed(since, SILENCE_MS) {
        pause(100);
        let now = storage::answers();
        if now != seen {
            seen = now;
            since = hal::timer_current_ticks();
        }
    }
    crate::serial_println!("kernel: the last writes do not end, what is missing is lost");
    halt_others();
    super::system::leave(REBOOT.load(Ordering::Relaxed))
}

/// End all programs and write what they left. Afterwards only this processor
/// runs, and the disks have everything.
pub(super) fn finish(show: impl FnOnce()) {
    // Nobody ends while it holds what a write needs.
    let calm = vfs::calm();
    let stopped = scheduler::stop_user_threads();
    // They wait for the locks of `calm` and would take them along.
    let start = hal::timer_current_ticks();
    while scheduler::ended_ones_run() && !passed(start, LEAVE_MS) {
        pause(1);
    }
    drop(calm);
    crate::serial_println!("kernel: stopped {} threads", stopped);
    show();

    crate::serial_println!("kernel: final filesystem sync...");
    vfs::sync_all();
    #[cfg(target_arch = "x86_64")]
    if crate::drivers::nt::stop_cards() {
        vfs::sync_all();
    }
    crate::serial_println!("kernel: halting other CPUs...");
    // A thread of the kernel may still use a disk. It gets to an end first.
    let _calm = vfs::calm();
    halt_others();
}

/// The last writes can end just when the time is up. Two processors that halt
/// each other would leave none, so only the first one goes on. The other waits
/// with interrupts on, until it is halted.
fn halt_others() {
    static CHOSEN: AtomicBool = AtomicBool::new(false);
    if CHOSEN.swap(true, Ordering::AcqRel) {
        loop {
            pause(1000);
        }
    }
    hal::halt_other_cpus();
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86::smp::wait_for_halted_cpus();
    hal::disable_interrupts();
}
