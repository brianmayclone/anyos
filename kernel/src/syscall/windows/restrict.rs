//! Restricted tokens. A token is a record of its process in user mode. What
//! it limits is held by the kernel, which only ever subtracts from the
//! rights of the caller.

use super::{current_process_pd, handles, last_error_address, write_user_u32};
use crate::memory::vma::reservation;
use crate::task::{restriction::{Limits, Restriction, JOB_ALL, JOB_CHILDLESS}, jobs, scheduler};

pub(super) const RESTRICT: u32 = 0x031d;

const SET_INFORMATION: u32 = 0x200;
const LIMITED_QUERY: u32 = 0x1000;
/// PROCESS_SET_QUOTA and PROCESS_TERMINATE, as for a job
const JOIN_JOB: u32 = 0x101;
/// Marks a successful query, so that no result is 0
const VALID: u64 = 1 << 63;
const ACTING_SHIFT: u32 = 20;

/// Operations: 0 limits of a process, 1 limits in force for this thread,
/// 2 run this thread with `bits`, 3 return it to its process, 4 tighten this
/// process, 5 run the first thread of another process with `bits`, 6 add `JOB_`
/// bits to a process, 7 limit its committed private memory to `bits` bytes, 8 limits
/// in force for the first thread of another process. The impersonation level is part
/// of `bits` for 2 and 5 and of the answer to 8.
///
/// Jobs are named by a number that only their creator can use: 9 new job, 10 put a
/// process into the job `bits`, 11 limit the processes of the job `handle` to `bits`
/// (`jobs::ANY` for no limit),
/// 12 count them, 13 end them with the status `bits`, 14 close the job. Its limits stay
/// in force for the members.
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
    let acting = (bits >> ACTING_SHIFT & 3) as u8;
    let set = |tid, more| if scheduler::set_thread_limits(tid, more, acting) { Ok(1) } else { Err(6) };
    let space = || current_process_pd().ok_or(6u32);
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
        6 if bits & !u64::from(JOB_ALL) == 0 => {
            scheduler::restrict_job(handles::first_thread(handle, JOIN_JOB)?, bits as u32).ok_or(6u32)?;
            Ok(1)
        }
        7 => {
            let space = scheduler::restrict_job(handles::first_thread(handle, JOIN_JOB)?, 0).ok_or(6u32)?;
            if reservation::limit(space, bits) { Ok(1) } else { Err(6) }
        }
        8 => {
            let limits = limits(handles::first_thread(handle, LIMITED_QUERY)?)?;
            Ok(limits.current.bits() | u64::from(limits.acting) << ACTING_SHIFT | VALID)
        }
        9 => scheduler::create_job(space()?).map(u64::from).ok_or(8),
        10 => scheduler::join_job(space()?, bits as u32, handles::first_thread(handle, JOIN_JOB)?).map(|()| 1),
        11 => if jobs::limit(space()?, handle as u32, bits as u32) { Ok(1) } else { Err(6) },
        12 => scheduler::active_in_job(space()?, handle as u32).map(|count| u64::from(count) | VALID).ok_or(6),
        13 => {
            scheduler::active_in_job(space()?, handle as u32).ok_or(6u32)?;
            scheduler::terminate_job(handle as u32, bits as u32);
            Ok(1)
        }
        14 => if jobs::close(space()?, handle as u32) { Ok(1) } else { Err(6) },
        _ => Err(87),
    }
}

/// Is this limit of a job in force for the caller?
pub(super) fn job_forbids(limit: u32) -> bool {
    scheduler::thread_limits(scheduler::current_tid()).is_none_or(|limits| limits.job & limit != 0)
}

/// May the caller start no process at all? Sets the error.
pub(super) fn spawn_forbidden() -> bool {
    let forbidden = job_forbids(JOB_CHILDLESS);
    if forbidden {
        write_user_u32(last_error_address(), 367); // ERROR_CHILD_PROCESS_BLOCKED
    }
    forbidden
}

/// Limits of a new process that is started with a token.
pub(super) fn child_limits(bits: u64) -> Option<Limits> {
    let caller = scheduler::thread_limits(scheduler::current_tid())?;
    let process = caller.process.with(Restriction::from_bits(bits));
    Some(Limits { process, current: process, acting: 0, job: caller.job, member: caller.member })
}
