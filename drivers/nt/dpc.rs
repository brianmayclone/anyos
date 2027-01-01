// SPDX-License-Identifier: MIT
//! KDPC importance and ordering on a driver's shared worker queue.
use alloc::collections::VecDeque;

pub(super) const MEDIUM: u32 = 1;
const HIGH: u8 = 2;
const MEDIUM_HIGH: u32 = 3;

/// Byte one of the Win64 KDPC, between Type and Number.
pub(super) unsafe extern "win64" fn set_importance(dpc: *mut u8, importance: u32) {
    if importance <= MEDIUM_HIGH {
        dpc.add(1).write(importance as u8);
    }
}

/// Sample before locking the queue. A later change only affects a new insertion.
pub(super) unsafe fn at_head(dpc: *const u8) -> bool {
    dpc.add(1).read() == HIGH
}

type Call = (usize, u64, u64, u64);

pub(super) fn enqueue(calls: &mut VecDeque<Call>, call: Call, first: bool) -> bool {
    if calls.iter().any(|entry| entry.0 == call.0) {
        return false;
    }
    // MediumHigh also goes to the tail. All levels share the worker's wake policy.
    if first {
        calls.push_front(call);
    } else {
        calls.push_back(call);
    }
    true
}
