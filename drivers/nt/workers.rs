// SPDX-License-Identifier: MIT
//! Threads for the work items of a driver. As in Windows, a few of them take one
//! item after the other. A driver that hands over a hundred at once would otherwise
//! run them all at the same time, and that of NVIDIA then has no memory left for
//! the next request.
//!
//! An item may wait for a later one. If none comes to an end for a while, one more
//! thread joins.
use super::{context::Domain, kernel};
use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::{collections::VecDeque, vec::Vec};

const USUAL: u32 = 4;
const MOST: u32 = 64;
/// Milliseconds without an end until one more thread joins
const PATIENCE: u32 = 200;
const STEP: u32 = 50;

#[derive(Default)]
struct State {
    waiting: VecDeque<u64>,
    threads: u32,
    /// How many came to an end
    ended: u32,
    watched: bool,
}
pub(super) struct Queue(Spinlock<State>);

impl Queue {
    pub(super) const fn new() -> Self {
        Self(Spinlock::new(State { waiting: VecDeque::new(), threads: 0, ended: 0, watched: false }))
    }
    fn change<T>(&self, what: impl FnOnce(&mut State) -> T) -> T {
        what(&mut self.0.lock())
    }
}

/// `item` belongs to the driver. `run` gets it on another thread.
pub(super) fn push(domain: &'static Domain, item: u64) {
    let (join, watch) = domain.work.change(|s| {
        s.waiting.push_back(item);
        let join = s.threads < USUAL;
        s.threads += u32::from(join);
        let watch = !join && !s.watched;
        s.watched |= watch;
        (join, watch)
    });
    if join {
        add(domain);
    }
    if watch {
        WATCHED.lock().push(domain);
        if scheduler::spawn_worker(watcher, 55, "nt_work_watch") == 0 {
            WATCHED.lock().retain(|d| !core::ptr::eq(*d, domain));
            domain.work.change(|s| s.watched = false);
        }
    }
}

/// It counts already.
fn add(domain: &'static Domain) {
    if !kernel::spawn_in(domain, worker as *const () as u64, domain as *const Domain as u64) {
        domain.work.change(|s| s.threads -= 1);
        crate::serial_println!("NT driver: no thread for a work item");
    }
}

unsafe extern "win64" fn worker(domain: *const Domain, _: u64) {
    let domain = &*domain;
    loop {
        let next = domain.work.change(|s| {
            let next = s.waiting.pop_front();
            s.threads -= u32::from(next.is_none());
            next
        });
        let Some(item) = next else { return };
        super::system::work_run(item as *mut u8);
        domain.work.change(|s| s.ended = s.ended.wrapping_add(1));
        // The others of this device have their turn in between.
        domain.exit();
        domain.enter();
        if domain.dead() {
            super::context::finish();
        }
    }
}

static WATCHED: Spinlock<Vec<&'static Domain>> = Spinlock::new(Vec::new());
extern "C" fn watcher() {
    let domain = WATCHED.lock().pop();
    if let Some(domain) = domain {
        let (mut last, mut quiet) = (None, 0);
        while !domain.dead() {
            super::context::pause(STEP);
            let ended = domain.work.change(|s| {
                s.watched = !s.waiting.is_empty();
                s.watched.then_some(s.ended)
            });
            let Some(ended) = ended else { break };
            quiet = if last == Some(ended) { quiet + STEP } else { 0 };
            last = Some(ended);
            if quiet >= PATIENCE && domain.work.change(|s| {
                let more = s.threads < MOST;
                s.threads += u32::from(more);
                more
            }) {
                quiet = 0;
                add(domain);
            }
        }
    }
    scheduler::exit_current(0);
}
