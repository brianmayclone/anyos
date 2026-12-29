// SPDX-License-Identifier: MIT
//! Decisions use consecutive samples from the existing 100 ms CPU monitor.
use super::PowerProfile;

/// 1 mains, 2 battery, 0 unknown. Slow firmware can leave both readings out
/// for a while. A computer that ran on battery keeps saving meanwhile.
/// `desktop`: the firmware calls it a desktop or server. Without a battery it
/// runs on mains, although it does not say so, but not against what an adapter
/// states. None: nothing was read yet.
pub(super) fn source(last: u32, status: Option<[u32; 5]>, desktop: bool) -> u32 {
    match status {
        Some([_, 0, online, ..]) if desktop && online != 0 => 1,
        Some([_, _, u32::MAX, u32::MAX, _]) if last == 2 => 2,
        Some([_, _, 1, _, _]) => 1,
        // Firmware can report only one of several adapters. Require discharge.
        Some([_, _, 0, state, _]) if state <= 7 && state & 1 != 0 => 2,
        _ => 0,
    }
}

/// Preferred_PM_Profile of the FADT: desktop, workstation or a server
pub(super) fn desktop(profile: u8) -> bool {
    matches!(profile, 1 | 3 | 4 | 5 | 7)
}

/// Speed of a processor that keeps the clock it is given. Each stands for a
/// value that the processor itself states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Level {
    /// The slowest clock
    Low,
    /// Intel: the highest one without turbo. AMD: the state after the fastest
    Base,
    Top,
}

#[derive(Default)]
pub(super) struct Policy {
    pub(super) band: u32,
    pub(super) hot: bool,
    quiet: u8,
    busy: u8,
    falling: u8,
}

impl Policy {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn update(&mut self, load: Option<u32>, temp: Option<i32>) {
        // This preference complements firmware cooling. Hold the limit if the
        // sensor disappears until a valid cool reading arrives.
        match temp {
            Some(t) if t >= 900 => self.hot = true,
            Some(t) if t <= 800 => self.hot = false,
            _ => {}
        }
        let count = |n: u8, yes| if yes { n.saturating_add(1) } else { 0 };
        self.quiet = count(self.quiet, matches!(load, Some(0..=10)));
        self.busy = count(self.busy, matches!(load, Some(75..=100)));
        self.falling = count(self.falling, matches!(load, Some(0..=50)));
        if self.quiet >= 10 {
            self.band = 1;
        } else if self.busy >= 3 {
            self.band = 2;
        } else if (self.band == 1 && matches!(load, Some(25..=100)))
            || (self.band == 2 && self.falling >= 5)
        {
            self.band = 0;
        }
    }

    /// For processors that do not raise the clock by themselves. So only idle
    /// computers get the lowest one, and the next sample with work ends it.
    pub(super) fn level(&self, profile: PowerProfile, source: u32) -> Level {
        use PowerProfile::*;
        match (profile, self.band) {
            (Performance, _) => Level::Top,
            (PowerSaver, 1) => Level::Low,
            (PowerSaver, _) => Level::Base,
            (Balanced, 1) if source == 2 => Level::Low,
            (Balanced, band) if self.hot || (source == 2 && band != 2) => Level::Base,
            (Balanced, _) => Level::Top,
        }
    }

    /// Does heat make a difference at the moment?
    pub(super) fn limited(&self, profile: PowerProfile, source: u32, fixed: bool) -> bool {
        let cool = Self { hot: false, band: self.band, ..Self::default() };
        if fixed {
            self.level(profile, source) != cool.level(profile, source)
        } else {
            self.effective(profile, source) != cool.effective(profile, source)
        }
    }

    pub(super) fn effective(&self, profile: PowerProfile, source: u32) -> PowerProfile {
        use PowerProfile::*;
        match (profile, self.band) {
            // On mains, short work after a rest keeps the full speed. The
            // processor lowers its clock by itself meanwhile.
            (Balanced, 1) if source != 1 => PowerSaver,
            // Many processors run at 90 to 95 °C by design. Heat only takes
            // back the extra speed, never what the user chose.
            (Balanced, 2) if source == 1 && !self.hot => Performance,
            _ => profile,
        }
    }
}

/// Remote total and idle counters may be published on separate instructions.
/// Discard incomplete samples. A single spike cannot request a boost.
pub(super) fn usage(old: (u32, u32), now: (u32, u32), interval: u32) -> Option<u32> {
    let total = now.0.wrapping_sub(old.0);
    let idle = now.1.wrapping_sub(old.1);
    if total < (interval / 2).max(1) || idle > total {
        return None;
    }
    Some(((total - idle) as u64 * 100 / total as u64) as u32)
}
