//! Sleep until the other side of a shared window has something new. Only for
//! the window host of Windows programs, see docs/wxe/waiting.md.

use crate::raw::{syscall3, SYS_WINDOW_NEWS};

/// Ask for this before looking at the shared memory.
pub fn number() -> u32 {
    syscall3(SYS_WINDOW_NEWS, 0, 0, 0)
}

/// Sleep until there was news after `number` or `ms` have passed, 100 at most.
pub fn wait(seen: u32, ms: u32) {
    syscall3(SYS_WINDOW_NEWS, 1, seen as u64, ms as u64);
}

/// Input and everything else from the desktop wakes `wait` as well. For the
/// thread that has started the user interface.
pub fn with_input() {
    syscall3(SYS_WINDOW_NEWS, 5, 0, 0);
}

/// Whether all windows that the program created earlier are on the desktop.
pub fn my_turn() -> bool {
    syscall3(SYS_WINDOW_NEWS, 3, 0, 0) != 0
}

/// The desktop has the window of this host now, the next one may follow.
pub fn placed() {
    syscall3(SYS_WINDOW_NEWS, 4, 0, 0);
}

/// Wake the thread that owns the window. Store everything first.
pub fn tell_owner() {
    syscall3(SYS_WINDOW_NEWS, 2, 0, 0);
}
