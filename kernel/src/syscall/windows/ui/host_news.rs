//! Wakes between a program and the native host of its window.
//!
//! Both sides share a `Surface`. Whoever has put something there tells the
//! other side afterwards. The host never names a thread: it can only reach the
//! owner of the window that it shows.

use super::*;
use crate::syscall::windows::waits::{self, News};

const NUMBER: u32 = 0;
const WAIT: u32 = 1;
const TELL_OWNER: u32 = 2;

/// Longest sleep between two looks at a request, if a wake went elsewhere.
const LOOK: u32 = 10;
/// How long a host may take to answer.
const PATIENCE: u32 = 4000;

/// Something for the host of a window is in the surface.
pub(super) fn tell_host(host: u32) {
    if host != 0 {
        waits::tell_thread(host);
    }
}

/// The host that shows the surface at this address of the current process.
fn host_of(surface: &Surface) -> u32 {
    let address = surface as *const Surface as u64;
    current_process_pd().and_then(|pd| desktop(pd, |d| {
        d.windows.iter().chain(&d.trays).find(|w| w.address == address).map(|w| w.host)
    })).flatten().unwrap_or(0)
}

/// The answer to the request that was just stored, None if there is none.
pub(super) fn answer(surface: &Surface) -> Option<u32> {
    let cmd = &surface.command;
    let done = || (cmd.op.load(Ordering::Acquire) == 0).then(|| cmd.result.load(Ordering::Relaxed));
    tell_host(host_of(surface));
    // A running host often answers before a sleep would begin.
    for _ in 0..4096 {
        if let Some(result) = done() {
            return Some(result);
        }
        core::hint::spin_loop();
    }
    let news = News::of_thread(scheduler::current_tid());
    let start = crate::syscall::handlers::sys_uptime_ms();
    loop {
        let seen = news.count();
        if let Some(result) = done() {
            return Some(result);
        }
        if surface.closed.load(Ordering::Acquire) != 0
            || scheduler::user_retirement_requested()
            || crate::syscall::handlers::sys_uptime_ms().wrapping_sub(start) >= PATIENCE
        {
            return None;
        }
        news.wait(seen, LOOK);
    }
}

/// Wait a moment for the host to take the last picture.
pub(super) fn wait_frame(surface: &Surface) {
    let news = News::of_thread(scheduler::current_tid());
    let seen = news.count();
    if surface.frame_ready.load(Ordering::Acquire) != 0 || surface.frame_protocol.load(Ordering::Acquire) != 1 {
        news.wait(seen, 2);
    }
}

/// System call of the host. `op` 0 is its number of news, 1 waits until that is
/// no longer `seen` or `ms` have passed, 2 tells the owner of its window.
pub(crate) fn dispatch(op: u32, seen: u32, ms: u32) -> u32 {
    let tid = scheduler::current_tid();
    let news = News::of_thread(tid);
    match op {
        NUMBER => return news.count(),
        WAIT => news.wait(seen, ms),
        TELL_OWNER => {
            let owner = WXE_PROCESSES.lock().iter().find_map(|p| {
                p.ui.windows.iter().chain(&p.ui.trays).find(|w| w.host == tid).map(|w| w.owner)
            });
            if let Some(owner) = owner {
                waits::tell_thread(owner);
            }
        }
        _ => {}
    }
    0
}
