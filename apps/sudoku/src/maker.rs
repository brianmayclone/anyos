//! Makes the next puzzle in a thread of its own, so that the window never waits.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

use crate::logic::{Grid, CELLS};
use crate::puzzle::{make, Random, LEVELS};

/// 0: nothing to do, otherwise the number of the level plus one.
static WANTED: AtomicU32 = AtomicU32::new(0);
/// The level of the finished puzzle plus one.
static READY: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
static PUZZLE: [AtomicU8; CELLS] = [const { AtomicU8::new(0) }; CELLS];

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
        let level = LEVELS[(wanted as usize - 1).min(3)];
        let changed = || WANTED.load(Ordering::Acquire) != wanted;
        if let Some((puzzle, _)) = make(level, &mut Random(random()), changed) {
            for (place, digit) in PUZZLE.iter().zip(puzzle) {
                place.store(digit, Ordering::Relaxed);
            }
            READY.store(wanted, Ordering::Release);
        }
    }
}

/// Have a puzzle of this level ready.
pub fn prepare(level: usize) {
    WANTED.store(level as u32 + 1, Ordering::Release);
    if !STARTED.swap(true, Ordering::AcqRel) {
        match anyos_std::process::Thread::spawn_with_stack(work, 256 * 1024, "puzzles") {
            // It lives as long as the program.
            Ok(thread) => core::mem::forget(thread),
            Err(_) => STARTED.store(false, Ordering::Release),
        }
    }
}

/// The prepared puzzle. None if it is not ready yet.
pub fn take(level: usize) -> Option<Grid> {
    prepare(level);
    if !STARTED.load(Ordering::Acquire) {
        return make(LEVELS[level], &mut Random(random()), || false).map(|(puzzle, _)| puzzle);
    }
    (READY.load(Ordering::Acquire) == level as u32 + 1).then(|| {
        let puzzle = core::array::from_fn(|n| PUZZLE[n].load(Ordering::Relaxed));
        READY.store(0, Ordering::Release);
        puzzle
    })
}
