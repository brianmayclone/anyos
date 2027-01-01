// SPDX-License-Identifier: MIT
//! Exercise the worker's scan disposition without a radio or real time.
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::vec::Vec;

#[path = "../../drivers/network/wlan/scan.rs"]
mod scan;

struct Control {
    enabled: bool,
    scan: Option<u64>,
    scan_cancelled: bool,
}
struct Lock(Mutex<Control>);
impl Lock {
    fn lock(&self) -> MutexGuard<'_, Control> {
        self.0.try_lock().unwrap()
    }
}
static RADIO: (Lock,) = (Lock(Mutex::new(Control {
    enabled: true,
    scan_cancelled: false,
    scan: Some(1),
})),);
static STOP: AtomicBool = AtomicBool::new(false);
static LOST: AtomicBool = AtomicBool::new(false);
static INTERRUPT: AtomicU32 = AtomicU32::new(0);
static SCANNED: AtomicBool = AtomicBool::new(false);
static RESULT: AtomicI32 = AtomicI32::new(-12);
static STARTS: AtomicU32 = AtomicU32::new(0);
static CANCELS: AtomicU32 = AtomicU32::new(0);
static TIME: AtomicU32 = AtomicU32::new(0);
static FINISH: AtomicBool = AtomicBool::new(false);
static FINISH_ON_CANCEL: AtomicBool = AtomicBool::new(false);
static POLL_DELAY: AtomicU32 = AtomicU32::new(0);
static FINAL_FRAME: AtomicBool = AtomicBool::new(false);

struct Frame;
fn collect(_: u64, heard: &mut Vec<Frame>) {
    if FINAL_FRAME.swap(false, Relaxed) {
        heard.push(Frame);
    }
}
fn microseconds() -> u64 {
    TIME.load(Relaxed).into()
}
fn pause(_: u32) {
    assert!(TIME.fetch_add(1_000_000, Relaxed) < 12_000_000);
}

unsafe fn wlan_scan() -> i32 {
    assert!(RADIO.0.lock().scan.is_some());
    STARTS.fetch_add(1, Relaxed);
    RESULT.load(Relaxed)
}
unsafe fn wlan_poll() {
    TIME.fetch_add(POLL_DELAY.load(Relaxed), Relaxed);
    match INTERRUPT.swap(0, Relaxed) {
        1 => STOP.store(true, Relaxed),
        2 => LOST.store(true, Relaxed),
        3 => {
            FINAL_FRAME.store(true, Relaxed);
            RADIO.0.lock().set_scan_enabled(false);
        }
        4 => {
            RADIO.0.lock().set_scan_enabled(false);
            RADIO.0.lock().set_scan_enabled(true);
        }
        _ => {}
    }
    if FINISH.load(Relaxed) {
        FINAL_FRAME.store(true, Relaxed);
        SCANNED.store(true, Relaxed);
    }
}
unsafe fn wlan_scan_cancel() {
    CANCELS.fetch_add(1, Relaxed);
    if FINISH_ON_CANCEL.load(Relaxed) {
        FINAL_FRAME.store(true, Relaxed);
        SCANNED.store(true, Relaxed);
    } else if STOP.load(Relaxed) || LOST.load(Relaxed) {
        // Acknowledge cancellation from the next poll.
        FINISH.store(true, Relaxed);
    }
}

#[test]
fn retry_scan_after_allocation_failure() {
    let mut heard = vec![Frame];
    assert!(
        scan::sweep(1, &mut heard),
        "allocation failure detached adapter"
    );
    assert!(heard.is_empty());
    assert_eq!(TIME.load(Relaxed), 0);
    assert_eq!(STARTS.load(Relaxed), 1);

    RADIO.0.lock().scan = Some(2);
    RESULT.store(0, Relaxed);
    FINISH.store(true, Relaxed);
    assert!(scan::sweep(1, &mut heard));
    assert_eq!(STARTS.load(Relaxed), 1);
    assert!(scan::sweep(2, &mut heard));
    assert!(SCANNED.load(Relaxed));
    assert_eq!(STARTS.load(Relaxed), 2);
    assert_eq!(CANCELS.load(Relaxed), 0);

    // Keep fail-closed handling for busy hardware and missing completion.
    RADIO.0.lock().scan = Some(3);
    RESULT.store(-16, Relaxed);
    assert!(!scan::sweep(3, &mut heard));
    RESULT.store(0, Relaxed);
    FINISH.store(false, Relaxed);
    assert!(!scan::sweep(3, &mut heard));
    assert_eq!(CANCELS.load(Relaxed), 1);

    // One long poll crosses both deadlines. Completion from either callback
    // must keep the worker alive and deliver the remaining frame.
    for (id, on_cancel) in [(4, false), (5, true)] {
        RADIO.0.lock().scan = Some(id);
        TIME.store(0, Relaxed);
        CANCELS.store(0, Relaxed);
        POLL_DELAY.store(11_000_000, Relaxed);
        FINISH.store(!on_cancel, Relaxed);
        FINISH_ON_CANCEL.store(on_cancel, Relaxed);
        assert!(scan::sweep(id, &mut heard), "completed scan timed out");
        assert_eq!(CANCELS.load(Relaxed), u32::from(on_cancel));
        assert_eq!(heard.len(), 1);
        assert_eq!(TIME.load(Relaxed), 11_000_000);
    }

    // Stop or restart requested by the first poll. The second poll
    // completes the scan, and the worker still owns the original signal.
    POLL_DELAY.store(0, Relaxed);
    FINISH_ON_CANCEL.store(false, Relaxed);
    for (signal, flag) in [(1, &STOP), (2, &LOST)] {
        RADIO.0.lock().scan = Some(6);
        FINISH.store(false, Relaxed);
        TIME.store(0, Relaxed);
        CANCELS.store(0, Relaxed);
        INTERRUPT.store(signal, Relaxed);
        assert!(scan::sweep(6, &mut heard));
        assert_eq!(TIME.load(Relaxed), 1_000_000, "late scan cancellation");
        assert!(flag.load(Relaxed));
        assert_eq!(CANCELS.load(Relaxed), 1);
        assert!(heard.is_empty(), "reported a cancelled scan frame");
        assert!(FINAL_FRAME.swap(false, Relaxed));
        let before = STARTS.load(Relaxed);
        assert!(scan::sweep(6, &mut heard));
        assert_eq!(STARTS.load(Relaxed), before);
        flag.store(false, Relaxed);
    }

    // Disable after enqueue but before dispatch. The outer loop still
    // needs the generation to complete the request.
    RADIO.0.lock().scan = Some(7);
    RADIO.0.lock().enabled = false;
    let before = STARTS.load(Relaxed);
    assert!(scan::sweep(7, &mut heard));
    assert_eq!(STARTS.load(Relaxed), before, "disabled scan reached driver");
    assert_eq!(RADIO.0.lock().scan, Some(7));

    // Disable during the first poll, then explicitly retry once enabled.
    RADIO.0.lock().enabled = true;
    FINISH.store(false, Relaxed);
    FINISH_ON_CANCEL.store(true, Relaxed);
    CANCELS.store(0, Relaxed);
    TIME.store(0, Relaxed);
    INTERRUPT.store(3, Relaxed);
    assert!(scan::sweep(7, &mut heard));
    assert_eq!(CANCELS.load(Relaxed), 1);
    assert_eq!(TIME.load(Relaxed), 0);
    assert!(SCANNED.load(Relaxed));
    assert!(heard.is_empty());
    assert!(FINAL_FRAME.swap(false, Relaxed));
    RADIO.0.lock().enabled = true;
    RADIO.0.lock().queue_scan(8);
    FINISH.store(true, Relaxed);
    assert!(scan::sweep(8, &mut heard));
    assert_eq!(STARTS.load(Relaxed), before + 2);
    assert_eq!(CANCELS.load(Relaxed), 1);

    let before = STARTS.load(Relaxed);
    {
        let mut q = RADIO.0.lock();
        q.queue_scan(9);
        q.set_scan_enabled(false);
        q.set_scan_enabled(true);
    }
    assert!(scan::sweep(9, &mut heard));
    assert_eq!(STARTS.load(Relaxed), before, "revived disabled scan");
    assert_eq!(RADIO.0.lock().scan, Some(9));

    RADIO.0.lock().queue_scan(10);
    FINISH.store(false, Relaxed);
    CANCELS.store(0, Relaxed);
    INTERRUPT.store(4, Relaxed);
    assert!(scan::sweep(10, &mut heard));
    assert_eq!(TIME.load(Relaxed), 0);
    assert_eq!(CANCELS.load(Relaxed), 1);
    assert!(heard.is_empty());
    assert!(FINAL_FRAME.swap(false, Relaxed));
    RADIO.0.lock().queue_scan(11);
    FINISH.store(true, Relaxed);
    assert!(scan::sweep(11, &mut heard));
    assert_eq!(STARTS.load(Relaxed), before + 2);
    assert_eq!(CANCELS.load(Relaxed), 1);

    assert_eq!(heard.len(), 1);

    // Poll reports completion and a fast disable/enable together.
    RADIO.0.lock().queue_scan(12);
    INTERRUPT.store(4, Relaxed);
    assert!(scan::sweep(12, &mut heard));
    assert!(heard.is_empty());
    assert!(FINAL_FRAME.swap(false, Relaxed));
    assert_eq!(CANCELS.load(Relaxed), 1);
}
