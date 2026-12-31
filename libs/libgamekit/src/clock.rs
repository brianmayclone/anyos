//! The time of a game. It stands still while the game is paused.

use anyos_std::{format, String};

#[derive(Default)]
pub struct Clock {
    /// Milliseconds up to the last start.
    before: u64,
    since: Option<u32>,
}

impl Clock {
    pub fn at(seconds: u64) -> Self {
        Self { before: seconds.saturating_mul(1000), since: None }
    }

    pub fn start(&mut self) {
        if self.since.is_none() {
            self.since = Some(anyos_std::sys::uptime_ms());
        }
    }

    pub fn stop(&mut self) {
        if let Some(since) = self.since.take() {
            self.before += anyos_std::sys::uptime_ms().wrapping_sub(since) as u64;
        }
    }

    pub fn runs(&self) -> bool {
        self.since.is_some()
    }

    pub fn seconds(&self) -> u64 {
        let now = self.since.map_or(0, |since| anyos_std::sys::uptime_ms().wrapping_sub(since) as u64);
        (self.before + now) / 1000
    }
}

/// `4:07` or `1:02:33`.
pub fn shown(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}
