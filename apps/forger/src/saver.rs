//! Saving beside the game: the state is taken in the loop, a thread of its
//! own writes it, however long the disk takes. One at a time.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU8, Ordering::*};

use anyos_std::process::Thread;

use crate::save::{save_world_snapshot, WorldSnapshot};

const IDLE: u8 = 0;
const WRITING: u8 = 1;
const DONE: u8 = 2;
const FAILED: u8 = 3;

struct Desk {
    state: AtomicU8,
    /// Belongs to the thread while it is WRITING, else to the game.
    work: UnsafeCell<Option<WorldSnapshot>>,
    /// Only the game touches it.
    thread: UnsafeCell<Option<Thread>>,
}

// `state` says whose turn it is.
unsafe impl Sync for Desk {}

static DESK: Desk = Desk { state: AtomicU8::new(IDLE), work: UnsafeCell::new(None), thread: UnsafeCell::new(None) };

fn write() {
    let work = unsafe { (*DESK.work.get()).take() };
    let done = work.is_some_and(|snapshot| save_world_snapshot(&snapshot));
    DESK.state.store(if done { DONE } else { FAILED }, Release);
}

/// Whether the last one is still being written.
pub fn busy() -> bool {
    DESK.state.load(Acquire) == WRITING
}

/// Write this while the game goes on. The caller asks `busy` before; if it is,
/// this waits. Only the main thread calls it.
pub fn begin(snapshot: WorldSnapshot) {
    settle();
    unsafe { *DESK.work.get() = Some(snapshot) };
    DESK.state.store(WRITING, Release);
    let thread = Thread::spawn_with_stack(write, 512 * 1024, "forger-save").ok();
    if thread.is_none() {
        write();
    }
    unsafe { *DESK.thread.get() = thread };
}

/// How the last one went, told once.
pub fn outcome() -> Option<bool> {
    let state = DESK.state.load(Acquire);
    if state != DONE && state != FAILED {
        return None;
    }
    // Its thread is at the end; dropping it frees the stack.
    unsafe { *DESK.thread.get() = None };
    DESK.state.store(IDLE, Release);
    Some(state == DONE)
}

/// Wait until nothing is being written, before the same file is written or
/// read otherwise.
pub fn settle() -> Option<bool> {
    while busy() {
        anyos_std::process::sleep(2);
    }
    outcome()
}
