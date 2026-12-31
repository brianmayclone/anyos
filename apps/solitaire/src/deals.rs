//! Looks for the next deal in a thread of its own, so that the window never
//! waits. With the option on, only a deal that the solver has won counts.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::game::{shuffled, Card, Table, CARDS};
use crate::solver;

/// 0: nothing to do. Otherwise the number of cards to draw, plus 10 if any deal will do.
static WANTED: AtomicU32 = AtomicU32::new(0);
static SEED: AtomicU64 = AtomicU64::new(0);
static READY: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

fn random() -> u64 {
    let mut bytes = [0u8; 8];
    anyos_std::sys::random(&mut bytes);
    u64::from_le_bytes(bytes) ^ anyos_std::sys::uptime_ms() as u64
}

fn work() {
    loop {
        let wanted = WANTED.load(Ordering::Acquire);
        if wanted == 0 || READY.load(Ordering::Acquire) == wanted {
            anyos_std::process::sleep(20);
            continue;
        }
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
    }
}

/// Have a deal ready for these options.
pub fn prepare(draw_count: u8, solvable: bool) {
    let wanted = draw_count as u32 + if solvable { 0 } else { 10 };
    WANTED.store(wanted, Ordering::Release);
    if !STARTED.swap(true, Ordering::AcqRel) {
        match anyos_std::process::Thread::spawn_with_stack(work, 256 * 1024, "deals") {
            // It lives as long as the program.
            Ok(thread) => core::mem::forget(thread),
            Err(_) => STARTED.store(false, Ordering::Release),
        }
    }
}

/// The prepared deal. None if it is not ready yet.
pub fn take(draw_count: u8, solvable: bool) -> Option<[Card; CARDS]> {
    prepare(draw_count, solvable);
    if !STARTED.load(Ordering::Acquire) {
        return Some(shuffled(random()));
    }
    let wanted = WANTED.load(Ordering::Acquire);
    (READY.load(Ordering::Acquire) == wanted).then(|| {
        let order = shuffled(SEED.load(Ordering::Acquire));
        READY.store(0, Ordering::Release);
        order
    })
}
