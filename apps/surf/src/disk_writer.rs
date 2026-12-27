// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Writes cached responses to the disk behind the page's back.
//!
//! A slow disk must neither delay handing a response to the page nor keep
//! the connection to its server occupied. The copy in memory exists before
//! an entry arrives here, so nothing waits for these files.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

/// More than this waits only when the disk cannot keep up. The response is
/// then simply not kept beyond this session.
const MAX_WAITING_BYTES: usize = 32 * 1024 * 1024;
const STACK_BYTES: usize = 256 * 1024;
const POLL_MS: u32 = 20;
const RETIRE_AFTER: u32 = 5_000 / POLL_MS;
const SAVE_COOKIES_AFTER: u32 = 1_000 / POLL_MS;

struct Entry {
    key: String,
    body: Vec<u8>,
    headers: String,
}

struct Queue {
    entries: VecDeque<Entry>,
    bytes: usize,
    /// A writer exists. It only changes together with the entries.
    running: bool,
}

static LOCK: AtomicBool = AtomicBool::new(false);
static mut QUEUE: Queue = Queue { entries: VecDeque::new(), bytes: 0, running: false };

fn with_queue<R>(f: impl FnOnce(&mut Queue) -> R) -> R {
    while LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    let result = f(unsafe { &mut *core::ptr::addr_of_mut!(QUEUE) });
    LOCK.store(false, Ordering::Release);
    result
}

/// Start the writer unless it runs. UI thread only: threads end together
/// with the thread that started them, and network workers retire.
pub(crate) fn ensure() {
    if with_queue(|queue| core::mem::replace(&mut queue.running, true)) {
        return;
    }
    match anyos_std::process::Thread::spawn_with_stack(run, STACK_BYTES, "surf-disk") {
        Ok(handle) => crate::track_worker(handle, STACK_BYTES),
        Err(_) => with_queue(|queue| queue.running = false),
    }
}

/// Keep a response on the disk soon.
pub(crate) fn put(key: &str, body: &[u8], headers: &str) {
    let size = body.len() + headers.len();
    if with_queue(|queue| queue.bytes + size > MAX_WAITING_BYTES) {
        return;
    }
    // Copy outside the lock, scripts have several megabytes.
    let entry = Entry { key: key.into(), body: body.to_vec(), headers: headers.into() };
    with_queue(|queue| {
        queue.bytes += size;
        queue.entries.push_back(entry);
    });
}

fn run() {
    let mut idle = 0;
    let mut rounds = 0u32;
    loop {
        rounds = rounds.wrapping_add(1);
        if rounds % SAVE_COOKIES_AFTER == 0 {
            crate::cookie_file::save();
        }
        let next = with_queue(|queue| {
            let entry = queue.entries.pop_front()?;
            queue.bytes -= entry.body.len() + entry.headers.len();
            Some(entry)
        });
        if let Some(entry) = next {
            idle = 0;
            crate::net_worker::disk_cache_put(&entry.key, &entry.body, &entry.headers);
            continue;
        }
        idle += 1;
        // A request in flight may still bring something to write.
        if idle > RETIRE_AFTER && !crate::net_worker::requests_in_flight()
            && with_queue(|queue| {
                queue.running = !queue.entries.is_empty();
                !queue.running
            })
        {
            anyos_std::process::exit(0);
        }
        anyos_std::process::sleep(POLL_MS);
    }
}
