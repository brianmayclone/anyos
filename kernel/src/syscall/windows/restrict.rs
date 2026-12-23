//! Restricted tokens. A token is a record of its process in user mode. What
//! it limits is held by the kernel, which only ever subtracts from the
//! rights of the caller.

use super::{current_process_pd, handles, last_error_address, write_user_u32};
use crate::task::{restriction::{Limits, Restriction}, scheduler};

pub(super) const RESTRICT: u32 = 0x031d;

const SET_INFORMATION: u32 = 0x200;
const LIMITED_QUERY: u32 = 0x1000;
/// Marks a successful query, so that no result is 0
const VALID: u64 = 1 << 63;

/// Operations: 0 limits of a process, 1 limits in force for this thread,
/// 2 run this thread with `bits`, 3 return it to its process, 4 tighten this
/// process, 5 run the first thread of another process with `bits`.
pub(super) fn dispatch(op: u32, handle: u64, bits: u64) -> u64 {
    match run(op, handle, bits) {
        Ok(value) => value,
        Err(error) => {
            write_user_u32(last_error_address(), error);
            0
        }
    }
}

fn run(op: u32, handle: u64, bits: u64) -> Result<u64, u32> {
    let own = scheduler::current_tid();
    let limits = |tid| scheduler::thread_limits(tid).ok_or(6u32);
    let answer = |limits: Restriction| Ok(limits.bits() | VALID);
    let more = Restriction::from_bits(bits);
    let set = |tid, more| if scheduler::set_thread_limits(tid, more) { Ok(1) } else { Err(6) };
    match op {
        0 if handle == u64::MAX => answer(limits(own)?.process),
        0 => answer(limits(handles::first_thread(handle, LIMITED_QUERY)?)?.process),
        1 => answer(limits(own)?.current),
        2 => set(own, Some(more)),
        3 => set(own, None),
        4 => {
            scheduler::restrict_process(current_process_pd().ok_or(6u32)?, more);
            Ok(1)
        }
        5 => set(handles::first_thread(handle, SET_INFORMATION)?, Some(more)),
        _ => Err(87),
    }
}

/// Limits of a new process that is started with a token.
pub(super) fn child_limits(bits: u64) -> Option<Limits> {
    let caller = scheduler::thread_limits(scheduler::current_tid())?;
    let process = caller.process.with(Restriction::from_bits(bits));
    Some(Limits { process, current: process })
}
