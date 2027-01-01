// SPDX-License-Identifier: MIT
//! One worker owns all driver callbacks. Link loss ends the current join,
//! whereas a hardware restart must unwind the entire device session.
use super::{wlan_poll, STOP};
use core::sync::atomic::{AtomicBool, Ordering};

pub(super) static LOST: AtomicBool = AtomicBool::new(false);
static RESTART: AtomicBool = AtomicBool::new(false);

pub(super) fn reset() {
    RESTART.store(false, Ordering::Release);
    LOST.store(false, Ordering::Release);
}

#[no_mangle]
extern "C" fn host_link_lost(restart: bool) {
    if restart {
        RESTART.store(true, Ordering::Release);
    }
    LOST.store(true, Ordering::Release);
}

// The radio stays attached during link cleanup. Do not promise work
// to the network manager once this session is ending.
pub(super) fn accepting() -> bool {
    !STOP.load(Ordering::Acquire) && !RESTART.load(Ordering::Acquire)
}

pub(super) fn poll() -> Result<bool, &'static str> {
    // A previous callback (including open or join) may already have asked
    // for a restart. Never poll that session again from the worker loop.
    if accepting() {
        unsafe { wlan_poll() };
    }
    if STOP.load(Ordering::Acquire) {
        return Err("stopped");
    }
    if RESTART.load(Ordering::Acquire) {
        return Err("driver requested a restart");
    }
    Ok(LOST.swap(false, Ordering::AcqRel))
}
