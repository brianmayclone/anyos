// SPDX-License-Identifier: MIT
//! A failed scan request need not end the adapter worker.
use super::{
    collect, microseconds, pause, wlan_poll, wlan_scan, wlan_scan_cancel, Frame, Vec, LOST, RADIO,
    SCANNED, STOP,
};
use core::sync::atomic::Ordering;

impl super::Control {
    pub(super) fn queue_scan(&mut self, id: u64) {
        self.scan = Some(id);
        self.scan_cancelled = false;
    }

    pub(super) fn set_scan_enabled(&mut self, on: bool) {
        self.enabled = on;
        // Re-enabling permits a new request but cannot revive this one.
        if !on && self.scan.is_some() {
            self.scan_cancelled = true;
        }
    }
}

// Only the outer worker consumes the restart request. Keep polling an
// accepted scan after cancellation until the driver releases it or times out.
fn cancelled(id: u64) -> bool {
    if STOP.load(Ordering::Acquire) || LOST.load(Ordering::Acquire) {
        return true;
    }
    // Keep the queued ID until the worker can complete it for the manager.
    let q = RADIO.0.lock();
    !q.enabled || q.scan_cancelled || q.scan != Some(id)
}

pub(super) fn sweep(id: u64, heard: &mut Vec<Frame>) -> bool {
    if cancelled(id) {
        return true;
    }
    SCANNED.store(false, Ordering::Release);
    heard.clear();
    // drivers/compat/linux/base.h. A rejected request has no outstanding
    // storage. Complete this scan empty and allow a later explicit retry.
    const ENOMEM: i32 = -12;
    match unsafe { wlan_scan() } {
        0 => {}
        ENOMEM => return true,
        _ => return false,
    }
    let start = microseconds();
    let mut stopped = false;
    while !SCANNED.load(Ordering::Acquire) {
        unsafe { wlan_poll() };
        // Poll and cancellation may both deliver completion synchronously.
        // Only time out a request that is still outstanding.
        if SCANNED.load(Ordering::Acquire) {
            break;
        }
        let interrupted = cancelled(id);
        if !interrupted {
            collect(id, heard);
        }
        let late = microseconds().wrapping_sub(start);
        if !stopped && (late > 8_000_000 || interrupted) {
            stopped = true;
            unsafe { wlan_scan_cancel() };
            if SCANNED.load(Ordering::Acquire) {
                break;
            }
        }
        if late > 10_000_000 {
            return false;
        }
        pause(2);
    }
    // Completion may arrive from the same poll that disabled the adapter
    // or from the cancellation callback. The outer loop clears unused frames.
    if !cancelled(id) {
        collect(id, heard);
    }
    true
}
