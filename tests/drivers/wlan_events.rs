// SPDX-License-Identifier: MIT
//! Exercise the worker poll and restart latch with simulated vendor callbacks.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

#[path = "../../drivers/network/wlan/events.rs"]
mod events;

extern "C" {
    fn host_link_lost(restart: bool);
}

use events::LOST;
use std::vec::Vec;
#[path = "../../drivers/network/wlan/scan.rs"]
mod scan;

#[path = "../../drivers/network/wlan/transition.rs"]
mod transition;
struct Control {
    enabled: bool,
    scan: Option<u64>,
    scan_cancelled: bool,
    active: Option<u64>,
    online: bool,
}
struct Lock;
impl Lock {
    fn lock(&self) -> Control {
        Control {
            enabled: true,
            scan_cancelled: false,
            scan: Some(5),
            active: Some(6),
            online: false,
        }
    }
}
static RADIO: (Lock,) = (Lock,);
struct Bss;
unsafe fn wlan_join(_: *const Bss) -> i32 {
    0
}
unsafe fn wlan_authorized() -> i32 {
    unreachable!()
}
unsafe fn wlan_associated(_: u16) -> i32 {
    unreachable!()
}
fn send(_: &[u8]) -> bool {
    unreachable!()
}
mod wifi {
    pub fn associated(_: u64, _: [u8; 6]) {
        unreachable!()
    }
}
mod network {
    pub fn select_wifi_primary(_: bool) -> bool {
        unreachable!()
    }
}
static STOP: AtomicBool = AtomicBool::new(false);
static SCANNED: AtomicBool = AtomicBool::new(false);
struct Frame;
fn collect(_: u64, _: &mut Vec<Frame>) {}
fn microseconds() -> u64 {
    0
}
fn pause(_: u32) {
    panic!("synchronous scan cancellation expected");
}
unsafe fn wlan_scan() -> i32 {
    0
}
unsafe fn wlan_scan_cancel() {
    SCANNED.store(true, Relaxed);
}

static CALLS: AtomicU32 = AtomicU32::new(0);
static SIGNAL: AtomicU32 = AtomicU32::new(0);

unsafe fn wlan_poll() {
    CALLS.fetch_add(1, Relaxed);
    match SIGNAL.swap(0, Relaxed) {
        1 => unsafe { host_link_lost(false) },
        2 => unsafe { host_link_lost(true) },
        3 => unsafe {
            host_link_lost(true);
            host_link_lost(false);
        },
        4 => unsafe {
            host_link_lost(false);
            host_link_lost(true);
        },
        5 => unsafe {
            host_link_lost(true);
            STOP.store(true, Relaxed);
        },
        _ => {}
    }
}

#[test]
fn distinguish_restart_from_link_loss() {
    events::reset();
    STOP.store(true, Relaxed);
    assert!(!events::accepting(), "accepted work during stop");
    STOP.store(false, Relaxed);
    assert!(events::accepting());
    assert_eq!(events::poll(), Ok(false));
    SIGNAL.store(1, Relaxed);
    assert_eq!(events::poll(), Ok(true));
    assert_eq!(events::poll(), Ok(false));
    assert!(events::accepting());
    assert_eq!(transition::join(6, &Bss), transition::Step::Accepted);
    for signal in [2, 3, 4] {
        SIGNAL.store(signal, Relaxed);
        assert!(events::poll().is_err(), "restart consumed as link loss");
        assert!(!events::accepting());
        assert_eq!(transition::join(6, &Bss), transition::Step::Cancelled);
        let before = CALLS.load(Relaxed);
        assert!(events::poll().is_err());
        assert_eq!(CALLS.load(Relaxed), before);
        events::reset();
        assert!(events::accepting());
        assert_eq!(events::poll(), Ok(false));
    }
    let before = CALLS.load(Relaxed);
    unsafe { host_link_lost(true) };
    assert!(events::poll().is_err());
    assert_eq!(CALLS.load(Relaxed), before);

    STOP.store(true, Relaxed);
    assert_eq!(events::poll(), Err("stopped"));
    STOP.store(false, Relaxed);
    events::reset();
    SIGNAL.store(5, Relaxed);
    assert_eq!(events::poll(), Err("stopped"));
    STOP.store(false, Relaxed);
    for signal in [1, 2, 3, 4] {
        events::reset();
        SIGNAL.store(signal, Relaxed);
        assert!(scan::sweep(5, &mut Vec::new()));
        assert!(SCANNED.load(Relaxed));
        if signal == 1 {
            assert_eq!(events::poll(), Ok(true));
            assert_eq!(events::poll(), Ok(false));
        } else {
            assert_eq!(events::poll(), Err("driver requested a restart"));
        }
    }
}
