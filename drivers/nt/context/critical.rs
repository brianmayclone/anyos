// SPDX-License-Identifier: MIT
//! Critical regions disable normal APCs for the calling thread only.
//! They do not raise IRQL, block special APCs, or hold the driver gate.
use super::current;
use core::sync::atomic::Ordering::Relaxed;

pub(crate) extern "win64" fn enter() {
    if let Some(thread) = current() {
        let _ = thread.critical.fetch_update(Relaxed, Relaxed, |n| n.checked_add(1));
    }
}

pub(crate) extern "win64" fn leave() {
    if let Some(thread) = current() {
        let _ = thread.critical.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1));
    }
}

pub(crate) extern "win64" fn disabled() -> u8 {
    u8::from(current().is_some_and(|thread| thread.critical.load(Relaxed) != 0))
}
