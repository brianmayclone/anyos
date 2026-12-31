// SPDX-License-Identifier: MIT
//! Bound each transmit batch to the live connection.
use super::{wlan_send, Vec, FAILED, IN_FLIGHT, LOST, PENDING, RADIO, STOP};
use core::sync::atomic::{AtomicU32, Ordering};

// Submission and completion run on the station worker. A vendor queue
// can retain an skb across leave, so tag each join before submitting.
// The compatibility layer reserves cookie zero for untracked frames.
static COOKIE: AtomicU32 = AtomicU32::new(0);

pub(super) fn next_cookie(previous: u32) -> u32 {
    previous.wrapping_add(1).max(1)
}

pub(super) fn begin() {
    let next = next_cookie(COOKIE.load(Ordering::Relaxed));
    COOKIE.store(next, Ordering::Relaxed);
    FAILED.store(0, Ordering::Release);
    PENDING.store(0, Ordering::Release);
}

#[no_mangle]
pub(super) extern "C" fn host_sent(cookie: u32, acknowledged: bool) {
    if cookie == 0 || cookie != COOKIE.load(Ordering::Relaxed) {
        return;
    }
    // Only a completion that returned a credit may change the failure streak.
    if PENDING
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
        .is_err()
    {
        return;
    }
    if acknowledged {
        FAILED.store(0, Ordering::Release);
    } else {
        FAILED.fetch_add(1, Ordering::AcqRel);
    }
}

fn interrupted() -> bool {
    STOP.load(Ordering::Acquire) || LOST.load(Ordering::Acquire)
}

pub(super) fn next(id: u64) -> Option<Vec<u8>> {
    if interrupted() || PENDING.load(Ordering::Acquire) >= IN_FLIGHT {
        return None;
    }
    let mut q = RADIO.0.lock();
    if q.active != Some(id) || !q.online {
        return None;
    }
    q.tx.pop_front()
}

// A send callback can request a restart. Check again before submitting
// even the final management frame, without consuming the worker signal.
pub(super) fn send(mpdu: &[u8]) -> bool {
    if interrupted() {
        return false;
    }
    let cookie = COOKIE.load(Ordering::Relaxed);
    PENDING.fetch_add(1, Ordering::AcqRel);
    let ok = unsafe { wlan_send(mpdu.as_ptr(), mpdu.len() as u32, cookie) } == 0;
    if !ok {
        host_sent(cookie, false);
    }
    ok
}
