//! Wakes between a program and the native host of its window.
//!
//! Both sides share a `Surface`. Whoever has put something there tells the
//! other side afterwards. The host never names a thread: it can only reach the
//! owner of the window that it shows.

use super::*;
use crate::ipc::event_bus;
use crate::syscall::windows::waits::{self, News};

const NUMBER: u32 = 0;
const WAIT: u32 = 1;
const TELL_OWNER: u32 = 2;
const MAY_PLACE: u32 = 3;
const PLACED: u32 = 4;
const INPUT: u32 = 5;

/// Longest sleep between two looks at a request, if a wake went elsewhere.
const LOOK: u32 = 10;
/// A host that starts on a busy computer can take seconds. While it lives, a
/// program must not take that for a refusal.
const PATIENCE: u32 = 20_000;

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
    let host = host_of(surface);
    tell_host(host);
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
            || host == 0
            || !scheduler::thread_exists(host)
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

/// Each window has a host of its own, and they start side by side. The desktop
/// puts a new window in front, so they announce their windows in the order in
/// which the program created them. None until the window is registered.
fn may_place(host: u32) -> Option<bool> {
    WXE_PROCESSES.lock().iter().find_map(|p| {
        let at = p.ui.windows.iter().position(|w| w.host == host)?;
        let owner = p.ui.windows[at].owner;
        Some(!p.ui.windows[..at].iter().any(|w| {
            w.owner == owner && !w.placed && !w.close_sent && w.quit.is_none()
        }))
    })
}

/// The desktop knows the window of this host. Returns the host of the next.
fn placed(host: u32) -> Option<u32> {
    WXE_PROCESSES.lock().iter_mut().find_map(|p| {
        let at = p.ui.windows.iter().position(|w| w.host == host)?;
        p.ui.windows[at].placed = true;
        let owner = p.ui.windows[at].owner;
        Some(p.ui.windows[at..].iter().find(|w| w.owner == owner && !w.placed).map_or(0, |w| w.host))
    })
}

/// System call of the host. `op` 0 is its number of news, 1 waits until that is
/// no longer `seen` or `ms` have passed, 2 tells the owner of its window and a thread
/// that waits with a picture for it. 3 asks
/// whether it may show its window to the desktop, 4 says that it has done so.
/// 5 makes everything that the desktop sends to this thread news as well.
pub(crate) fn dispatch(op: u32, seen: u32, ms: u32) -> u32 {
    let tid = scheduler::current_tid();
    let news = News::of_thread(tid);
    match op {
        NUMBER => return news.count(),
        WAIT => news.wait(seen, ms),
        TELL_OWNER => {
            let threads = WXE_PROCESSES.lock().iter_mut().find_map(|p| {
                p.ui.windows.iter_mut().chain(&mut p.ui.trays).find(|w| w.host == tid)
                    .map(|w| [w.owner, core::mem::take(&mut w.frame_waiter)])
            });
            for thread in threads.into_iter().flatten().filter(|&thread| thread != 0) {
                waits::tell_thread(thread);
            }
        }
        MAY_PLACE => return may_place(tid).unwrap_or(false) as u32,
        INPUT => {
            let channel = alloc::format!("compositor.reply.{tid}");
            event_bus::channel_tells(event_bus::djb2_hash(channel.as_bytes()), tid);
        }
        PLACED => {
            if let Some(next) = placed(tid) {
                tell_host(next);
            }
        }
        _ => {}
    }
    0
}
