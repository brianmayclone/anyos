//! Programs that only draw, for pages of others: `system/webview`.
//!
//! Such a program first opens all that it needs and then gives up the rest for
//! itself (`SYS_DRAW_ONLY`). From then on it has its memory, the time and the
//! connections and files that are already open. It opens nothing by name or
//! number, reaches no network and starts no programs. All its threads share
//! that, new threads and programs inherit it, and there is no way back.
use crate::syscall::*;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// A program has asked for it since the start, so that others pay nothing.
static BEGUN: AtomicBool = AtomicBool::new(false);

/// For the current process, for good.
pub fn enter() {
    BEGUN.store(true, Relaxed);
    super::scheduler::draw_only();
}

/// Without this, no thread has to be asked.
pub fn begun() -> bool {
    BEGUN.load(Relaxed)
}

/// Whether a refusal is written down. A page could cause any number of them,
/// and the log is slow.
pub fn may_tell(now_ms: u32) -> bool {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let last = LAST.load(Relaxed);
    now_ms.wrapping_sub(last) >= 1000 && LAST.compare_exchange(last, now_ms, Relaxed, Relaxed).is_ok()
}

pub fn is_current() -> bool {
    BEGUN.load(Relaxed) && super::scheduler::draws_only()
}

/// Calls that reach nothing outside of the program that makes them. Every list
/// of the only permitted calls begins with these.
pub fn harmless(call: u32) -> bool {
    matches!(
        call,
        SYS_EXIT | SYS_GETPID | SYS_GETPPID | SYS_YIELD | SYS_SLEEP | SYS_SLEEP_US | SYS_GETARGS
        | SYS_WORD | SYS_SIGRETURN | SYS_SIGACTION | SYS_SIGPROCMASK | SYS_GET_CAPABILITIES
        // Memory of its own
        | SYS_SBRK | SYS_MMAP | SYS_MUNMAP | SYS_MMAP64 | SYS_MUNMAP64 | SYS_MMAP_PAGEABLE
        // Time and chance
        | SYS_TIME | SYS_UPTIME | SYS_UPTIME_MS | SYS_TICK_HZ | SYS_RANDOM | SYS_RANDOM_STRONG
        // What is open already
        | SYS_READ | SYS_WRITE | SYS_CLOSE
        | SYS_GETUID | SYS_GETGID
    )
}

/// The only calls of a program that draws. Everything else is refused, also
/// what is added later. A capability is still needed where a call asks for one.
pub fn may_call(call: u32) -> bool {
    // `may_use_stream` has the last word about the connections.
    harmless(call) || matches!(call, SYS_THREAD_CREATE | SYS_DRAW_ONLY | SYS_LXE_UNIX)
}

/// Operations of `SYS_LXE_UNIX` with a connection, a listener or memory that
/// the program holds: accept (1), read (2), write (3), share memory (4), map
/// it (9), bytes waiting (13), wait (21). Not listening at a new name,
/// graphics cards or segments.
pub fn may_use_stream(operation: u64) -> bool {
    matches!(operation, 1..=4 | 9 | 13 | 21)
}
