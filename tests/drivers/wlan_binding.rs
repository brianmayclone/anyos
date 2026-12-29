// SPDX-License-Identifier: MIT
//! Exercise worker allocation and PCI binding lifetime without hardware.
use std::boxed::Box;
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

#[path = "../../drivers/network/wlan/binding.rs"]
mod binding;

struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> MutexGuard<'_, T> {
        self.0.try_lock().expect("lock held across callback")
    }
}
mod pci {
    pub type PciDevice = u32;
}
type Remappers<'a> = &'a str;
struct Bound(&'static str);
static LOCATION: Lock<Option<u32>> = Lock(Mutex::new(None));
static STATUS: Lock<(&str, &str)> = Lock(Mutex::new(("", "")));
static UNITS: Lock<Option<&str>> = Lock(Mutex::new(None));
static RESTING: Lock<Option<(u32, &str)>> = Lock(Mutex::new(None));
fn rested() -> bool {
    LOCATION.lock().is_none()
}
fn resume(device: &u32, units: Option<&'static str>) -> bool {
    binding::start(*device, c"test", units)
}
static BOUND: Lock<Option<u32>> = Lock(Mutex::new(None));
static TID: AtomicU32 = AtomicU32::new(0);
static SPAWNS: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static PAUSES: AtomicU32 = AtomicU32::new(0);
fn same_device(l: &u32, p: &u32) -> bool {
    l == p
}
fn uses(p: &u32) -> bool {
    LOCATION.lock().as_ref() == Some(p)
}
static NEXT: std::sync::Barrier = std::sync::Barrier::new(2);
static SYNC: std::sync::Barrier = std::sync::Barrier::new(2);
fn pause(ticks: u32) {
    assert_eq!(ticks, 100);
    assert!(STOP.load(Relaxed));
    let index = PAUSES.fetch_add(1, Relaxed);
    if index == 500 {
        binding::release();
        return;
    }
    if index == 152 {
        NEXT.wait();
        NEXT.wait();
    }
    if index == 151 {
        SYNC.wait();
        SYNC.wait();
    }
    if index == 0 {
        // Finish the old worker and dispatch a replacement before the
        // sleeping caller gets to observe the release.
        binding::release();
        assert!(binding::start(2, c"test", Some("other")));
        assert!(!STOP.load(Relaxed), "replacement inherited stop");
    }
}
fn status(s: &'static str) {
    STATUS.lock().1 = s;
}
extern "C" fn worker() {}
mod hal {
    use super::*;
    pub fn register_pci_binding(driver: Box<Bound>, device: u32) {
        assert_eq!(driver.0, "test");
        assert_eq!(*LOCATION.lock(), Some(device));
        assert!(BOUND.lock().replace(device).is_none());
    }
    pub fn unregister_pci_binding(device: &u32) {
        assert_eq!(*LOCATION.lock(), Some(*device));
        assert_eq!(BOUND.lock().take(), Some(*device));
    }
}
mod scheduler {
    use super::*;
    pub fn spawn_worker(_: extern "C" fn(), _: u8, _: &str) -> u32 {
        assert!(BOUND.lock().is_some());
        SPAWNS.fetch_add(1, Relaxed);
        TID.load(Relaxed)
    }
}
#[test]
fn release_failed_dispatch() {
    let ok = binding::start(1, c"test", Some("first"));
    assert!(LOCATION.lock().is_none(), "orphaned worker claim");
    assert!(BOUND.lock().is_none());
    assert!(!ok);
    assert_eq!(STATUS.lock().1, "worker allocation failed");
    assert!(!binding::start(1, c"test", None));
    assert_eq!(*STATUS.lock(), ("test", "DMA topology unavailable"));
    assert_eq!(SPAWNS.load(Relaxed), 1);
    TID.store(42, Relaxed);
    assert!(binding::start(1, c"test", Some("retry")));
    assert_eq!(*STATUS.lock(), ("test", "starting"));
    status("connected");
    assert!(!binding::start(2, c"other", None));
    assert_eq!(*STATUS.lock(), ("test", "connected"), "lost active status");
    assert!(!binding::start(2, c"other", Some("other")));
    assert_eq!(*STATUS.lock(), ("test", "connected"));
    assert_eq!(*LOCATION.lock(), Some(1));
    assert_eq!(*BOUND.lock(), Some(1));
    assert_eq!(*UNITS.lock(), Some("retry"));
    assert_eq!(SPAWNS.load(Relaxed), 2);
    assert!(binding::stop(&2));
    assert_eq!(PAUSES.load(Relaxed), 0);
    assert!(binding::stop(&1));
    assert!(uses(&2));
    assert!(!binding::stop(&2));
    assert_eq!(PAUSES.load(Relaxed), 151);
    assert!(!STOP.load(Relaxed));
    // Hold the newer caller inside pause until the older one times out.
    let first = std::thread::spawn(|| binding::stop(&2));
    SYNC.wait();
    let second = std::thread::spawn(|| binding::stop(&2));
    NEXT.wait();
    SYNC.wait();
    assert!(!first.join().unwrap());
    assert!(STOP.load(Relaxed));
    NEXT.wait();
    assert!(!second.join().unwrap());
    assert!(!STOP.load(Relaxed));
    binding::release();
    assert!(LOCATION.lock().is_none() && BOUND.lock().is_none());
    assert!(binding::start(2, c"test", Some("other")));
    binding::release();

    // Device 2 runs between early suspend and late wake.
    assert!(binding::start(1, c"test", Some("original")));
    PAUSES.store(0, Relaxed);
    binding::rest();
    assert!(uses(&2));
    binding::release();
    binding::wake();
    assert!(uses(&1));
    assert_eq!(*UNITS.lock(), Some("original"), "wrong topology after wake");
    binding::release();
    binding::wake();
    assert!(rested());

    assert!(binding::start(1, c"test", Some("original")));
    PAUSES.store(0, Relaxed);
    binding::rest();
    binding::wake();
    assert!(uses(&2));
    assert_eq!(*UNITS.lock(), Some("other"));
    binding::release();
    binding::wake();
    assert!(rested());

    // A second idle rest must preserve the first snapshot, but an
    // idle rest after wake must not resurrect the previous binding.
    assert!(binding::start(1, c"test", Some("saved")));
    PAUSES.store(500, Relaxed);
    binding::rest();
    assert!(rested());
    binding::rest();
    binding::wake();
    assert!(uses(&1), "repeat rest lost the saved binding");
    assert_eq!(*UNITS.lock(), Some("saved"));
    assert_eq!(PAUSES.load(Relaxed), 501);
    binding::release();
    binding::rest();
    binding::wake();
    assert!(rested());
}
