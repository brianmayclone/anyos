// SPDX-License-Identifier: MIT
//! Publish only station steps accepted by the driver for the current join.
use super::{wifi, wlan_associated, wlan_authorized, LOST, RADIO, STOP};
use core::sync::atomic::Ordering;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Step {
    Accepted,
    Refused,
    Cancelled,
}

// Only the worker loop consumes a pending signal.
fn interrupted() -> bool {
    STOP.load(Ordering::Acquire) || LOST.load(Ordering::Acquire)
}

fn cancelled(id: u64) -> bool {
    interrupted() || RADIO.0.lock().active != Some(id)
}

// A cancellation can replace the active generation while the worker is
// inside the vendor driver. Do not hold the radio lock over that call.
fn perform(id: u64, call: impl FnOnce() -> bool) -> Step {
    if cancelled(id) {
        return Step::Cancelled;
    }
    let accepted = call();
    if cancelled(id) {
        Step::Cancelled
    } else if accepted {
        Step::Accepted
    } else {
        Step::Refused
    }
}

pub(super) fn join(id: u64, target: &super::Bss) -> Step {
    perform(id, || unsafe { super::wlan_join(target) == 0 })
}

pub(super) fn request(id: u64, frame: &[u8]) -> Step {
    perform(id, || super::send(frame))
}

pub(super) fn associate(id: u64, peer: [u8; 6], aid: u16) -> Step {
    let step = perform(id, || unsafe { wlan_associated(aid) == 0 });
    if step != Step::Accepted {
        return step;
    }
    // Management checks the generation again under its own lock.
    wifi::associated(id, peer);
    Step::Accepted
}

pub(super) fn authorize(id: u64) -> Step {
    if cancelled(id) {
        return Step::Cancelled;
    }
    // Cancellation may run during the callback. Publish under the same
    // lock as cancellation without holding it across the driver call.
    let result = unsafe { wlan_authorized() };
    let mut q = RADIO.0.lock();
    if q.active != Some(id) || interrupted() {
        return Step::Cancelled;
    }
    if result != 0 {
        return Step::Refused;
    }
    q.online = true;
    Step::Accepted
}

pub(super) fn select(id: u64) -> Step {
    use super::{microseconds, network, pause, wlan_poll};
    let now = || microseconds() / 1000;
    let limit = now() + 500;
    loop {
        if cancelled(id) {
            return Step::Cancelled;
        }
        // The network layer also accepts a usable secondary WLAN alongside
        // Ethernet. A busy receive path returns false and needs a retry.
        let accepted = network::select_wifi_primary(true);
        if cancelled(id) {
            return Step::Cancelled;
        }
        if accepted {
            return Step::Accepted;
        }
        if now() >= limit {
            return Step::Refused;
        }
        unsafe { wlan_poll() };
        pause(1);
    }
}
