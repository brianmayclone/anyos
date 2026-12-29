// SPDX-License-Identifier: MIT
//! When to try again with a controller that stopped to respond.

/// The first pause. Each further one is twice as long.
const FIRST_MS: u32 = 1000;
const DOUBLINGS: u32 = 6;
/// After running for so long the pauses start over.
const WELL_MS: u32 = 5 * 60 * 1000;

#[derive(Clone, Copy, Default)]
pub(crate) struct Lost {
    since: u32,
    times: u32,
}

impl Lost {
    /// It was lost, or did not come back.
    pub(crate) fn again_after(&mut self, now: u32) {
        if now.wrapping_sub(self.since) >= WELL_MS {
            self.times = 0;
        }
        self.since = now;
        self.times += 1;
    }

    pub(crate) fn due(&self, now: u32) -> bool {
        let pause = FIRST_MS << (self.times.max(1) - 1).min(DOUBLINGS);
        self.times > 0 && now.wrapping_sub(self.since) >= pause
    }
}
