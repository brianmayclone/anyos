// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The clock of a movement. A slow computer leaves out pictures, because every picture
//! shows the time that has really passed.

use anyos_std::sys::uptime_ms;

#[derive(Default)]
pub struct Pace {
    /// Begins with the first picture, not while the slides are still being drawn.
    since: Option<u32>,
    last: u32,
    pictures: u32,
    longest: u32,
    drawing: u32,
}

impl Pace {
    /// Milliseconds since the first call.
    pub fn passed(&mut self) -> u32 {
        let now = uptime_ms();
        let since = *self.since.get_or_insert(now);
        if self.pictures > 0 {
            self.longest = self.longest.max(now.wrapping_sub(self.last));
        }
        self.last = now;
        now.wrapping_sub(since)
    }

    /// The picture for the last call of `passed` is with the system.
    pub fn shown(&mut self) {
        self.pictures += 1;
        self.drawing += uptime_ms().wrapping_sub(self.last);
    }

    /// One line in the log, to compare computers.
    pub fn report(&self, size: (usize, usize)) {
        if let Some(since) = self.since.filter(|_| self.pictures > 0) {
            anyos_std::println!(
                "anypresenter: {}x{}, {} pictures in {} ms, {} ms to draw one, {} ms the longest wait",
                size.0, size.1, self.pictures, self.last.wrapping_sub(since), self.drawing / self.pictures, self.longest
            );
        }
    }
}
