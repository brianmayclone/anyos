// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Background fetching of remote images for the HTML preview.
//!
//! The UI thread hands over a list of URLs together with a generation
//! number; a single worker thread downloads them one by one and parks the
//! raw bytes in a result queue that the UI thread drains. Results of an older
//! generation (the user selected another message meanwhile) are dropped.

use anyos_std::{String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};

/// At most this many images are fetched per message.
pub(crate) const MAX_IMAGES: usize = 48;
/// Larger downloads are discarded.
const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(crate) struct Fetched {
    pub(crate) owner: u32,
    pub(crate) url: String,
    pub(crate) data: Vec<u8>,
}

/// One queued download: owner (HTML view id), owner epoch at queue time, URL.
struct Job {
    owner: u32,
    epoch: u32,
    url: String,
}

static LOCK: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static mut EPOCHS: Vec<(u32, u32)> = Vec::new();
static mut JOBS: Vec<Job> = Vec::new();
static mut DONE: Vec<Fetched> = Vec::new();

fn lock() {
    while LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock() {
    LOCK.store(false, Ordering::Release);
}

fn epochs() -> &'static mut Vec<(u32, u32)> {
    unsafe { &mut *core::ptr::addr_of_mut!(EPOCHS) }
}

/// Bump and return the epoch of `owner` (lock must be held).
fn bump(owner: u32) -> u32 {
    let list = epochs();
    if let Some(e) = list.iter_mut().find(|e| e.0 == owner) {
        e.1 = e.1.wrapping_add(1);
        return e.1;
    }
    list.push((owner, 1));
    1
}

fn epoch_of(owner: u32) -> u32 {
    epochs().iter().find(|e| e.0 == owner).map_or(0, |e| e.1)
}

fn jobs() -> &'static mut Vec<Job> {
    unsafe { &mut *core::ptr::addr_of_mut!(JOBS) }
}

fn done() -> &'static mut Vec<Fetched> {
    unsafe { &mut *core::ptr::addr_of_mut!(DONE) }
}

/// Replace the pending work of `owner` with `urls`; poll with `drain`.
pub(crate) fn start(owner: u32, urls: Vec<String>) {
    lock();
    let epoch = bump(owner);
    jobs().retain(|j| j.owner != owner);
    done().retain(|d| d.owner != owner);
    // Reverse so `pop()` yields the first URL first.
    for url in urls.into_iter().rev().take(MAX_IMAGES) {
        jobs().push(Job { owner, epoch, url });
    }
    let spawn = !jobs().is_empty() && !ACTIVE.swap(true, Ordering::AcqRel);
    unlock();
    if spawn {
        if let Ok(handle) =
            anyos_std::process::Thread::spawn_with_stack(worker, 256 * 1024, "anymail-img")
        {
            core::mem::forget(handle);
        } else {
            ACTIVE.store(false, Ordering::Release);
        }
    }
}

/// Forget pending and finished downloads of `owner` (message changed).
pub(crate) fn cancel(owner: u32) {
    lock();
    bump(owner);
    jobs().retain(|j| j.owner != owner);
    done().retain(|d| d.owner != owner);
    unlock();
}

/// Take all finished downloads of `owner`.
pub(crate) fn drain(owner: u32) -> Vec<Fetched> {
    lock();
    let mut out = Vec::new();
    let mut i = 0;
    while i < done().len() {
        if done()[i].owner == owner {
            out.push(done().remove(i));
        } else {
            i += 1;
        }
    }
    unlock();
    out
}

/// True while downloads are still queued or running.
pub(crate) fn busy() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

fn worker() {
    loop {
        lock();
        let Some(job) = jobs().pop() else {
            ACTIVE.store(false, Ordering::Release);
            unlock();
            break;
        };
        unlock();

        let data = libhttp_client::get(&job.url);

        if let Some(data) = data {
            if data.len() <= MAX_BYTES {
                lock();
                if epoch_of(job.owner) == job.epoch {
                    done().push(Fetched { owner: job.owner, url: job.url, data });
                }
                unlock();
            }
        }
    }
    // A spawned thread has no return address (mmap zeroes it): kill it
    // explicitly like sync_worker does instead of returning.
    anyos_std::process::kill(anyos_std::process::getpid());
    loop {
        core::hint::spin_loop();
    }
}
