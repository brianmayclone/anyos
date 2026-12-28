//! What the rules need from the program around them: how much time has passed,
//! and a place for notes. Game and server hand it in at their start. Without
//! that, as in tests, time stands still and notes are dropped.

use core::fmt::Arguments;
use core::sync::atomic::{AtomicPtr, Ordering};

pub struct Outside {
    /// Milliseconds since the computer started.
    pub uptime: fn() -> u32,
    /// Takes one line.
    pub note: fn(Arguments),
}

static OUTSIDE: AtomicPtr<Outside> = AtomicPtr::new(core::ptr::null_mut());

pub fn set(outside: &'static Outside) {
    OUTSIDE.store(outside as *const _ as *mut _, Ordering::Release);
}

fn get() -> Option<&'static Outside> {
    // Only `set` stores here, and what it stores lives forever.
    unsafe { OUTSIDE.load(Ordering::Acquire).as_ref() }
}

pub fn uptime() -> u32 {
    get().map_or(0, |o| (o.uptime)())
}

pub fn note(line: Arguments) {
    if let Some(o) = get() {
        (o.note)(line);
    }
}
