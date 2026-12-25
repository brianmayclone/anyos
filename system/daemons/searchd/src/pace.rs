//! Work in short steps with long breaks.

use anyos_std::{process, sys};

/// Longest work without a break
const STEP_MS: u32 = 4;
/// Breaks are this many times longer than the work before. Work takes longer
/// while the computer is busy, and then the breaks grow with it.
const BREAK: u32 = 5;
const LONGEST_MS: u32 = 500;

pub struct Pace {
    since: u32,
}

impl Pace {
    pub fn new() -> Self {
        Pace { since: sys::uptime_ms() }
    }

    /// Call it often, between two pieces of work.
    pub fn rest(&mut self) {
        let worked = sys::uptime_ms().wrapping_sub(self.since);
        if worked >= STEP_MS {
            process::sleep(worked.saturating_mul(BREAK).min(LONGEST_MS));
            self.since = sys::uptime_ms();
        }
    }
}
