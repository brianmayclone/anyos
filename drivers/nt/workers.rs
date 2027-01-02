// SPDX-License-Identifier: MIT
//! Threads for the work items of a driver. As in Windows, a few of them take one
//! item after the other. A driver that hands over a hundred at once would otherwise
//! run them all at the same time, and that of NVIDIA then has no memory left for
//! the next request.
//!
//! An item may wait for a later one. If none comes to an end for a while, one more
//! thread joins.
mod active;
use super::{context::Domain, delay, kernel};
use crate::{sync::spinlock::Spinlock, task::scheduler};
use super::system::work::{Item, Waiting};
use alloc::vec::Vec;

const USUAL: u32 = 4;
const MOST: u32 = 64;
/// Milliseconds without an end until one more thread joins
const PATIENCE: u32 = 200;
const STEP: u32 = 50;

#[derive(Default)]
struct State {
    /// With the time at which each came
    waiting: Waiting,
    threads: u32,
    /// How many came to an end
    ended: u32,
    watched: bool,
    active: active::Active,
}
pub(super) struct Queue {
    state: Spinlock<State>,
    tracing: bool,
}

impl Queue {
    pub(super) fn new() -> Self {
        // Another driver may change the global trace level before this one stops.
        let state = State { waiting: Waiting::new(), active: active::Active::new(), ..State::default() };
        Self { state: Spinlock::new(state), tracing: super::trace::on() }
    }
    /// A snapshot under one lock. Never print while holding the queue.
    pub(super) fn trace_stop(&self, step: usize) {
        if !self.tracing {
            return;
        }
        let (queued, ended, (active, oldest, age)) = self.change(|s| {
            (s.waiting.len(), s.ended, s.active.sample(delay::now()))
        });
        crate::serial_println!(
            "NT stop work: step={} queued={} active={} ended={} oldest_tid={} age_ms={}",
            step, queued, active, ended, oldest, age / 10_000
        );
    }

    /// Nobody is left to run them. How many there were
    pub(super) fn forget(&self) -> usize {
        let (waiting, _active) = self.change(|s| {
            (core::mem::take(&mut s.waiting), core::mem::take(&mut s.active))
        });
        waiting.len()
    }
    fn change<T>(&self, what: impl FnOnce(&mut State) -> T) -> T {
        what(&mut self.state.lock())
    }
}

/// The callback runs on another thread of this domain.
pub(super) fn push(domain: &'static Domain, item: Item) {
    let (join, watch) = domain.work.change(|s| {
        if domain.dead() || !s.waiting.push(item, delay::now()) {
            return (false, false);
        }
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
        if scheduler::spawn_worker(watcher, domain.priority(super::context::DRIVERS), "nt_work_watch") == 0 {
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
        let trace = domain.work.tracing.then(scheduler::current_tid);
        let next = domain.work.change(|s| {
            let next = s.waiting.pop();
            if let Some(tid) = trace.filter(|_| next.is_some()) {
                s.active.begin(tid, delay::now());
            }
            s.threads -= u32::from(next.is_none());
            next
        });
        let Some((item, since)) = next else { return };
        delay::over(delay::What::Work, since, domain);
        let argument = item.argument();
        super::trace::work("begins", argument);
        item.run();
        super::trace::work("ends", argument);
        domain.work.change(|s| {
            if let Some(tid) = trace {
                s.active.end(tid);
            }
            s.ended = s.ended.wrapping_add(1);
        });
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
