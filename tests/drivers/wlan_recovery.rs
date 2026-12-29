// SPDX-License-Identifier: MIT
//! Model worker dispatch and retry pauses without touching PCI.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
}

#[path = "../../drivers/network/wlan/recovery.rs"]
mod recovery;

struct Remappers<'a>(&'a bool);
impl Remappers<'_> {
    fn idle(&self) -> bool {
        *self.0
    }
}
static BUSY: AtomicBool = AtomicBool::new(false);
mod wifi {
    pub fn available() -> bool {
        super::BUSY.load(super::Relaxed)
    }
}
const FINAL: &str = "fatal";
static STOP: AtomicBool = AtomicBool::new(false);
static ATTEMPTS: AtomicU32 = AtomicU32::new(0);
static SLEEPS: AtomicU32 = AtomicU32::new(0);
static STOP_AT: AtomicU32 = AtomicU32::new(0);
static RESETS: AtomicU32 = AtomicU32::new(0);
struct Location;
static LOCATION: Location = Location;
impl Location {
    fn lock(&self) -> Option<()> {
        Some(())
    }
}
mod pci {
    use super::*;
    pub fn reset(_: &(), _: fn(u32)) -> bool {
        RESETS.fetch_add(1, Relaxed);
        true
    }
}
fn microseconds() -> u64 {
    SLEEPS.load(Relaxed) as u64 * 100_000
}
fn status(_: &'static str) {}
fn session() -> &'static str {
    assert!(!STOP.load(Relaxed), "opened session after stop");
    assert!(ATTEMPTS.fetch_add(1, Relaxed) < 4);
    "retry"
}
fn pause(ticks: u32) {
    assert_eq!(ticks, 100);
    if SLEEPS.fetch_add(1, Relaxed) + 1 == STOP_AT.load(Relaxed) {
        STOP.store(true, Relaxed);
    }
}

#[test]
fn stop_before_reopening_radio() {
    // First and last sleep of each backoff, pre-dispatch and exhaustion.
    for (at, attempts, sleeps) in [
        (1, 1, 1),
        (10, 1, 10),
        (11, 2, 11),
        (110, 2, 110),
        (111, 3, 111),
        (710, 3, 710),
        (0, 0, 0),
        (711, 4, 710),
    ] {
        STOP.store(at == 0, Relaxed);
        STOP_AT.store(at, Relaxed);
        recovery::run(&Remappers(&true));
        assert_eq!(ATTEMPTS.swap(0, Relaxed), attempts);
        assert_eq!(RESETS.swap(0, Relaxed), attempts);
        assert_eq!(SLEEPS.swap(0, Relaxed), sleeps);
    }

    for (idle, busy) in [(false, false), (true, true), (false, true)] {
        BUSY.store(busy, Relaxed);
        recovery::run(&Remappers(&idle));
        assert_eq!(
            RESETS.swap(0, Relaxed),
            0,
            "PCI reset despite blocked start"
        );
        assert_eq!(ATTEMPTS.swap(0, Relaxed), 0);
        assert_eq!(SLEEPS.swap(0, Relaxed), 710);
    }
    BUSY.store(false, Relaxed);
    recovery::run(&Remappers(&true));
    assert_eq!(ATTEMPTS.load(Relaxed), 4);
    assert_eq!(RESETS.load(Relaxed), 4);
}
