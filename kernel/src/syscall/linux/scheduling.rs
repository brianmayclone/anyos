//! Linux non-real-time scheduling. Both ABIs use a single signed int
//! for sched_param. The native scheduler owns the per-thread policy.
use super::*;
use crate::task::scheduler::{self, LinuxSchedule, LinuxScheduleError};

const OTHER: i32 = 0;
const BATCH: i32 = 3;

fn target(pid: i32) -> Result<u32, i32> {
    match pid {
        0 => Ok(scheduler::current_tid()),
        1.. => scheduler::linux_pid_native(pid as u32).ok_or(ESRCH),
        _ => Err(EINVAL),
    }
}

fn failure(error: LinuxScheduleError) -> u64 {
    linux_err(match error {
        LinuxScheduleError::Missing => ESRCH,
        LinuxScheduleError::Denied => EPERM,
    })
}

pub(super) fn set(pid: i32, policy: Option<i32>, param: u64) -> u64 {
    if pid < 0 || param == 0 {
        return linux_err(EINVAL);
    }
    let Some(bytes) = handlers::helpers::copy_user_bytes(param, 4, 4) else {
        return linux_err(EFAULT);
    };
    let priority = i32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let tid = match target(pid) {
        Ok(tid) => tid,
        Err(errno) => return linux_err(errno),
    };
    let op = match policy {
        Some(OTHER | BATCH) if priority == 0 => LinuxSchedule::SetBatch(policy == Some(BATCH)),
        None if priority == 0 => LinuxSchedule::SetParameters,
        // FIFO and RR would require both a real-time scheduler and
        // permission to elevate. Never report success for those requests.
        Some(1 | 2) if (1..=99).contains(&priority) => {
            return linux_err(if scheduler::current_thread_uid() == 0 { EOPNOTSUPP } else { EPERM });
        }
        Some(5) if priority == 0 => return linux_err(EOPNOTSUPP), // SCHED_IDLE
        _ => return linux_err(EINVAL),
    };
    scheduler::linux_schedule(tid, op).map_or_else(failure, |_| 0)
}

pub(super) fn get(pid: i32, param: Option<u64>) -> u64 {
    if param == Some(0) {
        return linux_err(EINVAL);
    }
    let tid = match target(pid) {
        Ok(tid) => tid,
        Err(errno) => return linux_err(errno),
    };
    let batch = match scheduler::linux_schedule(tid, LinuxSchedule::Query) {
        Ok(value) => value,
        Err(error) => return failure(error),
    };
    if let Some(ptr) = param {
        if !handlers::helpers::copy_to_user_bytes(ptr, &[0; 4], 4) {
            return linux_err(EFAULT);
        }
        return 0;
    }
    if batch { BATCH as u64 } else { OTHER as u64 }
}
