//! Looks for the next deal in a thread of its own, so that the window never
//! waits. With the option on, only a deal that the solver has won counts.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use libgamekit::worker::Worker;

use crate::game::{shuffled, Card, Table, CARDS};
use crate::solver;

/// 0: nothing to do. Otherwise the number of cards to draw, plus 10 if any deal will do.
static WANTED: AtomicU32 = AtomicU32::new(0);
static SEED: AtomicU64 = AtomicU64::new(0);
static READY: AtomicU32 = AtomicU32::new(0);
static WORKER: Worker = Worker::new("deals", work);

fn random() -> u64 {
    let mut bytes = [0u8; 8];
    anyos_std::sys::random(&mut bytes);
    u64::from_le_bytes(bytes) ^ anyos_std::sys::uptime_ms() as u64
}

fn is_open() -> bool {
    let wanted = WANTED.load(Ordering::Acquire);
    wanted != 0 && READY.load(Ordering::Acquire) != wanted
}

fn work() {
    WORKER.run(is_open, || {
        let wanted = WANTED.load(Ordering::Acquire);
        let mut seed = random();
        let changed = || WANTED.load(Ordering::Acquire) != wanted;
        while wanted < 10 && !changed() {
            let table = Table::deal(&shuffled(seed), wanted as u8);
            if solver::solve(&table, solver::EFFORT, changed).is_some() {
                break;
            }
            seed = seed.wrapping_add(1);
        }
        if !changed() {
            SEED.store(seed, Ordering::Release);
            READY.store(wanted, Ordering::Release);
        }
    });
}

/// Have a deal ready for these options. False if there is no thread for it.
pub fn prepare(draw_count: u8, solvable: bool) -> bool {
    WANTED.store(draw_count as u32 + if solvable { 0 } else { 10 }, Ordering::Release);
    !is_open() || WORKER.wake()
}

/// The prepared deal. None if it is not ready yet.
pub fn take(draw_count: u8, solvable: bool) -> Option<[Card; CARDS]> {
    if !prepare(draw_count, solvable) {
        return Some(shuffled(random()));
    }
    let wanted = WANTED.load(Ordering::Acquire);
    (READY.load(Ordering::Acquire) == wanted).then(|| {
        let order = shuffled(SEED.load(Ordering::Acquire));
        READY.store(0, Ordering::Release);
        order
    })
}
