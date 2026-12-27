//! Saving beside the game: the state is taken in the loop, a thread of its
//! own writes it, however long the disk takes. One at a time.

use alloc::string::String;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU8, Ordering::*};

use anyos_std::process::Thread;

use crate::save::{save_world_snapshot, WorldSnapshot};

const IDLE: u8 = 0;
const WRITING: u8 = 1;
const DONE: u8 = 2;
const FAILED: u8 = 3;

/// Writes a file by its name.
pub type Write = fn(&str, &str) -> bool;

enum Work {
    World(WorldSnapshot),
    /// Name and text of a private file.
    Text(Write, String, String),
}

struct Desk {
    state: AtomicU8,
    /// Belongs to the thread while it is WRITING, else to the game.
    work: UnsafeCell<Option<Work>>,
    /// Only the game touches it.
    thread: UnsafeCell<Option<Thread>>,
}

// `state` says whose turn it is.
unsafe impl Sync for Desk {}

static DESK: Desk = Desk { state: AtomicU8::new(IDLE), work: UnsafeCell::new(None), thread: UnsafeCell::new(None) };

fn write() {
    let work = unsafe { (*DESK.work.get()).take() };
    let done = match work {
        Some(Work::World(snapshot)) => save_world_snapshot(&snapshot),
        // It tells by itself if it fails; `outcome` is about worlds.
        Some(Work::Text(write, name, text)) => {
            write(&name, &text);
            true
        }
        None => false,
    };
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
    start(Work::World(snapshot));
}

/// Write a small file beside the game with `write`. False if something else is
/// being written or its outcome was not asked for yet; try again later.
pub fn begin_text(write: Write, name: &str, text: String) -> bool {
    let free = DESK.state.load(Acquire) == IDLE;
    if free {
        start(Work::Text(write, String::from(name), text));
    }
    free
}

fn start(work: Work) {
    unsafe { *DESK.work.get() = Some(work) };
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
