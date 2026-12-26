//! Starts the graphics service when the first program wants Vulkan, see
//! docs/graphics-api.md. After an error the next program starts it again. It
//! needs memory, so it ends when no program has used it for a while.
//!
//! A thread of the kernel starts it. So it has the rights of the system and not
//! those of the program that asked, and does not end with that program.
use super::service;
use crate::{
    arch::hal,
    fs::vfs::tmpfs::native_path,
    memory::{heap, physical, FRAME_SIZE},
    task::{loader, scheduler},
};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const FILE: &str = "/System/bin/graphics-service";
/// How long a program waits for the start.
const PATIENCE_MS: u32 = 15_000;
/// After a failure programs get their answer at once for this long.
const PAUSE_MS: u32 = 10_000;
const UNUSED_MS: u32 = 120_000;
const STILL_RUNS: [u32; 2] = [u32::MAX - 1, u32::MAX - 2];

/// From the decision to start it until its process is gone.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Time of the last failure, zero for none.
static FAILED: AtomicU32 = AtomicU32::new(0);

fn ticks(ms: u32) -> u32 {
    (ms as u64 * hal::timer_frequency_hz() / 1000) as u32
}
fn since(start: u32) -> u32 {
    hal::timer_current_ticks().wrapping_sub(start)
}
fn pause(ms: u32) {
    scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(ticks(ms).max(1)));
}

/// Whether one more worker fits. Each has threads for all processors, and their
/// stacks are kernel memory, which everything else needs as well.
pub fn room() -> bool {
    const FREE: usize = 256 << 20;
    heap::heap_stats().0 <= heap::HEAP_MAX_SIZE / 2 && physical::free_frame_count() >= FREE / FRAME_SIZE
}

/// Whether the service works, after starting it if necessary.
pub fn ready() -> bool {
    let start = hal::timer_current_ticks();
    loop {
        if service::caps().is_some() {
            return true;
        }
        let failed = FAILED.load(Ordering::Acquire);
        if (failed != 0 && since(failed) < ticks(PAUSE_MS))
            || since(start) >= ticks(PATIENCE_MS)
            || scheduler::user_retirement_requested()
        {
            return false;
        }
        if !ACTIVE.swap(true, Ordering::AcqRel) {
            if !native_path(FILE) || scheduler::spawn(watch, 100, "graphics-start") == 0 {
                fail();
                return false;
            }
        }
        pause(5);
    }
}

fn fail() {
    FAILED.store(hal::timer_current_ticks().max(1), Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
}

extern "C" fn watch() {
    match loader::load_and_run_linux_with_args(FILE, "graphics-service", "") {
        Ok(tid) if follow(tid) => {
            FAILED.store(0, Ordering::Release);
            ACTIVE.store(false, Ordering::Release);
        }
        Ok(_) => fail(),
        Err(why) => {
            crate::serial_println!("[WARN] Graphics service: cannot be started, {}", why);
            fail();
        }
    }
    scheduler::exit_current(0);
}

/// Returns when its process has ended, with whether it had worked. Then the
/// next program may start it at once, otherwise only after a pause.
fn follow(tid: u32) -> bool {
    let mut used = hal::timer_current_ticks();
    let mut done = false;
    let mut worked = false;
    loop {
        if !STILL_RUNS.contains(&scheduler::try_waitpid(tid)) {
            return worked;
        }
        worked |= service::caps().is_some();
        if service::in_use() {
            used = hal::timer_current_ticks();
        } else if !done && since(used) >= ticks(UNUSED_MS) && service::retire() {
            done = true;
            scheduler::kill_linux_process(tid);
        }
        pause(if done || !worked { 10 } else { 500 });
    }
}
