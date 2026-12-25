//! Asks once whether a mail server may be trusted whose certificate was
//! refused. The question itself belongs to the system.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::process;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

struct Asked {
    /// Servers asked about since the program started.
    before: Vec<String>,
    /// The server the window waits for.
    open: Option<String>,
}

struct Shared {
    lock: AtomicBool,
    data: UnsafeCell<Asked>,
}
// SAFETY: the data is only reached through `with`, which holds the lock.
unsafe impl Sync for Shared {}

static SHARED: Shared = Shared {
    lock: AtomicBool::new(false),
    data: UnsafeCell::new(Asked { before: Vec::new(), open: None }),
};

fn with<T>(work: impl FnOnce(&mut Asked) -> T) -> T {
    while SHARED.lock.swap(true, Ordering::Acquire) {
        process::yield_cpu();
    }
    let result = work(unsafe { &mut *SHARED.data.get() });
    SHARED.lock.store(false, Ordering::Release);
    result
}

/// The id of a thread is what `getpid` returns to it.
static WINDOW_THREAD: AtomicU32 = AtomicU32::new(0);

/// Called by the thread that owns the window.
pub fn init() {
    WINDOW_THREAD.store(process::getpid(), Ordering::Relaxed);
}

/// The user starts something with a server, so questions are welcome again.
pub fn ask_again() {
    with(|asked| asked.before.clear());
}

/// `true` if the user trusts the server now and the caller may connect again.
pub fn offer(host: &str) -> bool {
    if process::getpid() == WINDOW_THREAD.load(Ordering::Relaxed) {
        // The window must stay alive, so the user tries again after the answer.
        let free = with(|asked| {
            let free = asked.open.is_none();
            if free {
                asked.open = Some(host.into());
            }
            free
        });
        if free {
            crate::spawn_detached(ask_for_window, 256 * 1024, "mail-trust");
        }
        return false;
    }
    let first = with(|asked| {
        let first = !asked.before.iter().any(|name| name == host);
        if first {
            asked.before.push(host.into());
        }
        first
    });
    first && libtls::ask(host)
}

fn ask_for_window() {
    if let Some(host) = with(|asked| asked.open.clone()) {
        libtls::ask(&host);
    }
    with(|asked| asked.open = None);
}
