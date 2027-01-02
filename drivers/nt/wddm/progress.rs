// SPDX-License-Identifier: MIT
//! Where a driver is while it starts or stops its card, twice a second. One that hangs
//! then shows in the log how far it came, also without a trace.
use super::super::{context::{self, Domain}, memory};
use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::{Acquire, Relaxed, Release}};

const EVERY_MS: u32 = 500;
/// A start takes about 15 seconds. Later ones come as single lines, this far apart.
const LATE: usize = 50;
const LINES: usize = 20;
/// Steps until a driver that stops its card goes round in a circle
const CIRCLE: usize = 6;

/// Place in the image, interrupts and deferred calls until then
type Place = (u64, u32, u32);
static WATCHED: Spinlock<Option<&'static Domain>> = Spinlock::new(None);
static PLACES: Spinlock<Vec<Place>> = Spinlock::new(Vec::new());
/// It stops its card. Otherwise it starts it.
static STOPS: AtomicBool = AtomicBool::new(false);
static RUNS: AtomicBool = AtomicBool::new(false);
/// Changes with each start, so that the watcher of an earlier one does not go on
static ROUND: AtomicU32 = AtomicU32::new(0);

pub(super) fn begins(domain: &'static Domain, stops: bool) {
    if stops { domain.work.trace_stop(0); }
    STOPS.store(stops, Release);
    *WATCHED.lock() = Some(domain);
    PLACES.lock().clear();
    ROUND.fetch_add(1, Release);
    RUNS.store(true, Release);
    scheduler::spawn_worker(watch, 50, "nt_progress");
}

extern "C" fn watch() {
    let round = ROUND.load(Acquire);
    let mut n = 0;
    loop {
        context::pause(EVERY_MS);
        let domain = *WATCHED.lock();
        let (Some(domain), true) = (domain, RUNS.load(Acquire) && ROUND.load(Acquire) == round) else { break };
        if domain.dead() {
            // The thread that started it does not come back.
            tell("ended meanwhile");
            break;
        }
        let rip = domain.holder.last();
        let place = (
            memory::image_at(rip).map_or(rip, |base| rip - base),
            domain.line.count.load(Relaxed),
            domain.ran(),
        );
        n += 1;
        if STOPS.load(Acquire) && matches!(n, 1 | CIRCLE | 10 | 20) {
            domain.work.trace_stop(n);
        }
        // A stop takes less than a second. What the driver does over and over after that
        // names what it waits for, if its calls are followed.
        if STOPS.load(Acquire) && n == CIRCLE {
            super::super::trace::events_again();
            super::super::calls::counts_places();
        } else if STOPS.load(Acquire) && n == CIRCLE + 4 {
            super::super::calls::tell_places();
        }
        if n <= LATE {
            let mut all = PLACES.lock();
            if all.try_reserve(1).is_ok() {
                all.push(place);
            }
            drop(all);
            if n == LATE {
                tell("still at it");
            }
        } else if n % 10 == 0 && n / 10 <= LATE / 10 + LINES {
            crate::serial_println!("NT display: still {}, at {:#x}, {} interrupts, {} deferred calls", doing(), place.0, place.1, place.2);
        }
    }
    scheduler::exit_current(0);
}

pub(super) fn over() {
    RUNS.store(false, Release);
    *WATCHED.lock() = None;
    tell("over");
}

fn doing() -> &'static str {
    if STOPS.load(Acquire) { "stopping" } else { "starting" }
}
fn tell(what: &str) {
    let places = core::mem::take(&mut *PLACES.lock());
    if places.is_empty() {
        return;
    }
    crate::serial_println!("NT display: {}, {}, every {} ms at{}", doing(), what, EVERY_MS, line(&places));
    crate::serial_println!("NT display: {}, {}, memory for the card: {}", doing(), what, super::super::system::runs_given());
}

/// The same place only once, with how often it came in a row
fn line(places: &[Place]) -> String {
    let mut text = String::new();
    for group in places.chunk_by(|a, b| a == b) {
        let (at, interrupts, deferred) = group[0];
        text.push_str(&alloc::format!(" {:#x}({},{})x{}", at, interrupts, deferred, group.len()));
    }
    text
}
