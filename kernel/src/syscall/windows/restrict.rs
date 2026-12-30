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
///
/// 15 adds the `RULE_` bits to this process and returns all of its rules. They cannot be
/// taken back.
/// 16 decides whether processes that members of the job `handle` start stay outside.
/// 18 runs this thread as the user and group `handle` with the limits `bits`. Only a
/// process of the system account without limits can do this. Others need a call of
/// that user, see `run_thread_as`. The answer is 2 if the thread keeps its own
/// number and only knows the user. 3 takes it back. 19 writes
/// the user and group of the process to `handle`, whoever the thread runs as.
/// 20 protects the process `handle` from others before it runs.
/// 17 finds the job with the name at `bits`, or creates it if `handle` is not 0. Bit 32
/// of the answer says that it was there.
/// 21 is like 13 but leaves out this process, which can belong to its own job.
pub(super) fn dispatch(op: u32, handle: u64, bits: u64) -> u64 {
    match run(op, handle, bits) {
        Ok(value) => value,
        Err(error) => {
            write_user_u32(last_error_address(), error);
            0
        }
    }
}

/// ProhibitDynamicCode: private memory and image pages do not become executable.
pub(super) const RULE_FIXED_CODE: u32 = 1;
/// MicrosoftSignedOnly: libraries come from System32, or their signature was
/// checked by the loader of the process (`APPROVED`).
pub(super) const RULE_SIGNED_IMAGES: u32 = 2;
/// The process is protected from others, see `protection`.
pub(super) const RULE_PROTECTED: u32 = 4;
/// Flag of a load request in the bits above those of LoadLibraryEx
pub(super) const APPROVED: u64 = 1 << 31;

fn rules(add: u32) -> Option<u32> {
    let pd = current_process_pd()?;
    let mut table = super::WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    process.rules |= add;
    Some(process.rules)
}

/// Whether the rules of this process keep `protection` from being given to memory
pub(super) fn code_blocked(protection: u32) -> bool {
    protection & 0xf0 != 0 && rules(0).is_some_and(|rules| rules & RULE_FIXED_CODE != 0)
}

pub(super) fn image_blocked(path: &str, approved: bool) -> bool {
    const SYSTEM: &str = "/System/var/wxe/drive_c/Windows/System32/";
    !approved && !(path.starts_with(SYSTEM) && !path.contains("/../"))
        && rules(0).is_some_and(|rules| rules & RULE_SIGNED_IMAGES != 0)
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
        1 => answer(limits(own)?.shown()),
        2 => set(own, Some(more)),
        3 => set(own, None),
        4 => {
            scheduler::restrict_process(current_process_pd().ok_or(6u32)?, more);
            Ok(1)
        }
        15 if bits & !u64::from(RULE_FIXED_CODE | RULE_SIGNED_IMAGES) == 0 =>
            rules(bits as u32).map(|rules| u64::from(rules) | VALID).ok_or(6),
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
        #[cfg(target_arch = "x86_64")]
        20 => super::protection::protect(handle).map(|()| 1),
        9 => scheduler::create_job(space()?).map(u64::from).ok_or(8),
        10 => scheduler::join_job(space()?, bits as u32, handles::first_thread(handle, JOIN_JOB)?).map(|()| 1),
        11 => if jobs::limit(space()?, handle as u32, bits as u32) { Ok(1) } else { Err(6) },
        12 => scheduler::active_in_job(space()?, handle as u32).map(|count| u64::from(count) | VALID).ok_or(6),
        13 | 21 => {
            let caller = space()?;
            scheduler::active_in_job(caller, handle as u32).ok_or(6u32)?;
            scheduler::terminate_job(handle as u32, bits as u32, (op == 21).then_some(caller));
            Ok(1)
        }
        16 => if jobs::release_children(space()?, handle as u32, bits != 0) { Ok(1) } else { Err(6) },
        18 => {
            // The upper half names the call that this thread answers.
            let (who, call) = (handle as u32, (handle >> 32) as u32);
            if scheduler::run_thread_as(who as u16, (who >> 16) as u16, more, acting, 0) {
                return Ok(1);
            }
            // A token of root only gives its name and no right. So no call has to
            // vouch for it: services keep such a token for work that they finish
            // after the answer.
            if (who, call) == (0, 0) && scheduler::run_thread_as(0, 0, more, acting, crate::task::restriction::new_loan()) {
                return Ok(2);
            }
            match super::rpc::act_for_caller(who, call, more, acting) {
                Some(true) => Ok(1),
                Some(false) => Ok(2),
                None => Err(1314),
            }
        }
        19 => {
            let (uid, gid) = scheduler::current_process_identity();
            if write_user_u32(handle, u32::from(uid) | u32::from(gid) << 16) { Ok(1) } else { Err(998) }
        }
        17 => super::job_names::open(space()?, bits, handle != 0)
            .map(|(job, found)| u64::from(job) | u64::from(found) << 32 | VALID),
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
    Some(Limits { process, current: process, acting: 0, job: caller.job, member: caller.member, home: None, loan: 0, lent: false, local_only: caller.local_only, draw_only: caller.draw_only, command: caller.command, asker: caller.asker })
}
