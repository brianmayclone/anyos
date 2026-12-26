//! Sleeping on a word in memory, for native programs: 526(address, op, value, ms).
//! Locks and rings in shared memory need it, so that a thread sleeps without
//! asking again and again, and goes on as soon as another one has written.
//! Linux programs have the same as futex. A word in shared memory is the same
//! word in every program that maps it, whatever the program.
use super::linux::{futex_wait_word, futex_wake_addr};

/// value: what the word must still contain. ms: at most, `FOREVER` for no limit.
const WAIT: u64 = 0;
/// value: how many threads at most. Returns how many it were.
const WAKE: u64 = 1;
const FOREVER: u64 = u32::MAX as u64;

/// Results of WAIT. The word may have its old value again, so callers look.
const CHANGED: u64 = 0;
const TIME_OVER: u64 = 1;
/// A signal has arrived.
const INTERRUPTED: u64 = 2;
/// No word at this address, or an unknown operation.
const INVALID: u64 = u64::MAX;

pub(super) fn call(address: u64, op: u64, value: u64, ms: u64) -> u64 {
    let Ok(value) = u32::try_from(value) else { return INVALID };
    match op {
        WAIT if ms <= FOREVER => match futex_wait_word(address, value, (ms != FOREVER).then_some(ms as u32)) as i64 {
            0 | EAGAIN => CHANGED,
            ETIMEDOUT => TIME_OVER,
            EFAULT | EINVAL => INVALID,
            _ => INTERRUPTED,
        },
        WAKE if ms == 0 && address % 4 == 0 && super::handlers::helpers::is_user_range_accessible(address, 4) => {
            futex_wake_addr(address, value) as u64
        }
        _ => INVALID,
    }
}

// What the wait returns, negative as for Linux programs.
const EAGAIN: i64 = -11;
const EFAULT: i64 = -14;
const EINVAL: i64 = -22;
const ETIMEDOUT: i64 = -110;
