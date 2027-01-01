// SPDX-License-Identifier: MIT
//! Information about the calling display driver thread. A priority that it asks for is
//! remembered and reported, but the scheduler keeps all threads of a driver at the same
//! level: one below the programs could hold the gate or a mutex and get no time, and every
//! other thread of the driver would wait for it.
use super::super::{context, kernel};
use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;

const CURRENT: u64 = (-2i64) as u64;
const BAD_HANDLE: u32 = 0xc000_0008;
const BAD_LENGTH: u32 = 0xc000_0004;
const INVALID: u32 = 0xc000_000d;
const DENIED: u32 = 0xc000_0022;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NORMAL: i32 = 8;
/// Thread, its object and its priority, if that is not the normal one
static RANKS: Spinlock<Vec<(u32, u64, i32)>> = Spinlock::new(Vec::new());

fn caller(handle: u64, change: bool) -> Result<u32, u32> {
    if context::irql() != 0 {
        return Err(0xc000_0184); // STATUS_INVALID_DEVICE_STATE
    }
    let tid = scheduler::current_tid();
    let own = kernel::own_thread(tid);
    if handle != CURRENT && Some(handle) != own {
        return Err(BAD_HANDLE);
    }
    if change && own.is_none() {
        return Err(DENIED);
    }
    Ok(tid)
}

fn current_rank(tid: u32) -> i32 {
    let own = kernel::own_thread(tid);
    RANKS.lock().iter().find(|(t, object, _)| *t == tid && Some(*object) == own).map_or(NORMAL, |r| r.2)
}

fn apply(tid: u32, rank: i32) -> u32 {
    let Some(object) = kernel::own_thread(tid).filter(|_| (1..=31).contains(&rank)) else {
        return DENIED;
    };
    let mut ranks = RANKS.lock();
    // Threads that have ended go as well.
    ranks.retain(|(t, o, _)| *t != tid && kernel::own_thread(*t) == Some(*o));
    if rank != NORMAL {
        ranks.push((tid, object, rank));
    }
    0
}

// Ke calls take a thread object, not the ZwCurrentThread pseudo-handle.
// The NT model exposes only the caller's own driver-created object here.
fn owner(object: u64) -> Option<u32> {
    if context::irql() != 0 || object == 0 {
        return None;
    }
    let tid = scheduler::current_tid();
    (kernel::own_thread(tid) == Some(object)).then_some(tid)
}

pub(super) extern "win64" fn priority(object: u64) -> i32 {
    owner(object).map_or(0, current_rank)
}

pub(super) extern "win64" fn change_priority(object: u64, rank: i32) -> i32 {
    let Some(tid) = owner(object) else { return 0 };
    let old = current_rank(tid);
    apply(tid, rank);
    old
}

/// THREAD_BASIC_INFORMATION for the one-processor system seen by the driver.
pub(super) unsafe extern "win64" fn query(
    handle: u64,
    class: u32,
    out: *mut u8,
    bytes: u32,
    needed: *mut u32,
) -> u32 {
    if class != 0 {
        return UNSUPPORTED;
    }
    let tid = match caller(handle, false) {
        Ok(tid) => tid,
        Err(e) => return e,
    };
    if !needed.is_null() {
        needed.write_unaligned(48);
    }
    if bytes != 48 {
        return BAD_LENGTH;
    }
    if out.is_null() {
        return INVALID;
    }
    let rank = current_rank(tid);
    // Pending, no user TEB, system process, thread, affinity, current/base priority.
    let values = [
        0x103u64,
        0,
        4,
        u64::from(tid),
        1,
        (rank as u64) * 0x1_0000_0001,
    ];
    out.cast::<[u64; 6]>().write_unaligned(values);
    0
}

pub(super) unsafe extern "win64" fn set(
    handle: u64,
    class: u32,
    data: *const u8,
    bytes: u32,
) -> u32 {
    if !matches!(class, 1 | 2) {
        return UNSUPPORTED;
    }
    let tid = match caller(handle, true) {
        Ok(tid) => tid,
        Err(e) => return e,
    };
    if bytes != 4 {
        return BAD_LENGTH;
    }
    if data.is_null() {
        return INVALID;
    }
    let value = data.cast::<i32>().read_unaligned();
    let rank = match (class, value) {
        (1, 1..=31) => value,          // ThreadPriority
        (2, -2..=2) => NORMAL + value, // ThreadBasePriority increment
        (2, _) => return UNSUPPORTED,
        _ => return INVALID,
    };
    apply(tid, rank)
}

// The display kernel has no guarded regions. APC_LEVEL (1) and above
// disable even special kernel APCs.
pub(super) extern "win64" fn apcs_disabled() -> u8 {
    u8::from(context::irql() >= 1)
}
