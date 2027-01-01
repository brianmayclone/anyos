//! The session of the desktop: who is signed in, and when somebody used the computer.
use crate::syscall::handlers::{self, is_compositor, COMPOSITOR_PD, COMPOSITOR_TID};
use core::sync::atomic::Ordering;

// Only expose elapsed time to the system scheduler. No input data is retained.
pub(super) static LAST_DESKTOP_INPUT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// The same with input of a remote viewer and before sign-in. 0 until the first one.
static LAST_USE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Root wants every program to close before a restart.
static CLOSE_ALL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

// A single snapshot ties a content-free clipboard counter to its login.
// A process left behind on logout must not observe the next user's changes.
static CLIPBOARD: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub(crate) fn desktop_clipboard_sequence(session: u32) -> u32 {
    let value = CLIPBOARD.load(Ordering::Acquire);
    if session != 0 && value >> 32 == session as u64 { value as u32 } else { 0 }
}

static SESSION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// The sign-in that a program gets from its creator: the one of the desktop if
/// that starts it, otherwise `None`, and it keeps the one of the creator.
/// Takes no lock, the scheduler asks for every new thread.
pub(crate) fn given_sign_in() -> Option<u32> {
    is_compositor().then(|| SESSION.load(Ordering::Acquire))
}

/// Only the compositor can publish the foreground user. The high half is
/// a generation so even a logout followed by login as the same user
/// invalidates existing remote connections. Zero means no desktop.
pub fn sys_desktop_session(op: u32) -> u32 {
    use core::sync::atomic::AtomicU32;
    use crate::task::scheduler;
    static GENERATION: AtomicU32 = AtomicU32::new(0);
    static FRAME: AtomicU32 = AtomicU32::new(0);
    // A counter is enough for consumers to skip duplicate captures.
    // It never grants access to the framebuffer.
    if op == 3 {
        return FRAME.load(Ordering::Acquire);
    }
    if op == 5 {
        if !scheduler::current_thread_is_root() || SESSION.load(Ordering::Acquire) == 0 {
            return 0;
        }
        return handlers::sys_uptime_ms().wrapping_sub(LAST_DESKTOP_INPUT.load(Ordering::Relaxed));
    }
    if op == 10 {
        let last = LAST_USE.load(Ordering::Relaxed);
        if !scheduler::current_thread_is_root() || last == 0 {
            return u32::MAX;
        }
        return handlers::sys_uptime_ms().wrapping_sub(last);
    }
    if op == 11 {
        let root = scheduler::current_thread_is_root();
        if root { CLOSE_ALL.store(true, Ordering::Release); }
        return root as u32;
    }
    // Programs with windows end when this changes.
    if op == 8 {
        return COMPOSITOR_TID.load(Ordering::Acquire);
    }
    if op != 0 && !is_compositor() {
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    if matches!(op, 1 | 2) {
        handlers::capture::logout();
    }
    match op {
        0 => {
            let id = SESSION.load(Ordering::Acquire);
            if id == 0 { return 0; }
            let owner = COMPOSITOR_TID.load(Ordering::Acquire);
            match scheduler::thread_page_directory(owner) {
                Some(pd) if pd.as_u64() == COMPOSITOR_PD.load(Ordering::Acquire) => id,
                _ => 0,
            }
        }
        1 => {
            let generation = GENERATION.fetch_add(1, Ordering::Relaxed) % 65534 + 1;
            let id = generation << 16 | scheduler::current_thread_uid() as u32;
            LAST_DESKTOP_INPUT.store(handlers::sys_uptime_ms(), Ordering::Relaxed);
            CLIPBOARD.store((id as u64) << 32 | 1, Ordering::Release);
            SESSION.store(id, Ordering::Release);
            id
        }
        2 => {
            CLIPBOARD.store(0, Ordering::Release);
            let ended = SESSION.swap(0, Ordering::AcqRel);
            // What somebody approved for this user does not outlive the sign-in.
            #[cfg(target_arch = "x86_64")]
            scheduler::terminate_approved(ended);
            0
        }
        4 => FRAME.fetch_add(1, Ordering::Release).wrapping_add(1),
        12 => CLOSE_ALL.swap(false, Ordering::AcqRel) as u32,
        9 => {
            LAST_USE.store(handlers::sys_uptime_ms().max(1), Ordering::Relaxed);
            0
        }
        6 => {
            // Only the compositor reaches this branch. Zero is reserved
            // for callers without an active desktop.
            let id = SESSION.load(Ordering::Acquire);
            if id == 0 { return 0; }
            let next = desktop_clipboard_sequence(id).wrapping_add(1).max(1);
            CLIPBOARD.store((id as u64) << 32 | next as u64, Ordering::Release);
            next
        }
        _ => 0,
    }
}
