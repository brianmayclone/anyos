//! What an app keeps awake. anyOS counts every call as activity once, so
//! nothing stays behind when the app or this program ends.
use super::app;
use anyos_std::sys;

const DISPLAY: u32 = 1;
const SYSTEM: u32 = 2;
/// Often enough for the shortest time after which anyOS rests, one minute.
pub(super) const EVERY_MS: u32 = 20_000;
/// An app that forgets its request must not drain the battery.
const LONGEST_MS: u32 = 60 * 60 * 1000;

pub(super) struct Awake {
    wanted: u32,
    /// Since when the computer has to stay awake.
    since: u32,
    /// The window is in front. It is not when it is minimized or behind the lock.
    pub(super) front: bool,
}

impl Awake {
    pub(super) fn new() -> Self {
        Self { wanted: 0, since: 0, front: true }
    }

    pub(super) fn want(&mut self, kinds: u32) {
        if kinds & SYSTEM != 0 && self.wanted & SYSTEM == 0 {
            self.since = sys::uptime_ms();
        }
        self.wanted = kinds;
    }

    /// Display and computer.
    fn now(&self) -> (bool, bool) {
        (
            self.wanted & DISPLAY != 0 && self.front,
            self.wanted & SYSTEM != 0 && sys::uptime_ms().wrapping_sub(self.since) < LONGEST_MS,
        )
    }
}

pub(super) fn tick() {
    let a = app();
    let (display, system) = a.awake.now();
    if !a.closing && (display || system) {
        sys::stay_awake(display, system);
    }
}
