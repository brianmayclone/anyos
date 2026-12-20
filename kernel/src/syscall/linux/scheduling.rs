//! Linux non-real-time scheduling. Both ABIs use a single signed int
//! for sched_param. The native scheduler owns the per-thread policy.
use super::*;
use crate::task::scheduler::{self, LinuxSchedule, LinuxScheduleError};

const OTHER: i32 = 0;
const BATCH: i32 = 3;

// Querying the Linux priority range does not grant real-time scheduling.
pub(super) fn priority_bound(policy: i32, maximum: bool) -> u64 {
    match policy {
        1 | 2 => if maximum { 99 } else { 1 }, // FIFO, RR
        OTHER | BATCH | 5 | 6 | 7 => 0, // also IDLE, DEADLINE, EXT
        _ => linux_err(EINVAL),
    }
}

pub(super) fn target(pid: i32) -> Result<u32, i32> {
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

fn attributes(pid: i32) -> Result<(u32, i32), u64> {
    let tid = target(pid).map_err(linux_err)?;
    let (batch, priority) = scheduler::linux_schedule(tid, LinuxSchedule::Query).map_err(failure)?;
    // Invert the existing LXE setpriority mapping. A thread launched
    // directly by anyOS may start outside the Linux nice range.
    let nice = (80 - i32::from(priority)).clamp(-20, 19);
    Ok((if batch { BATCH } else { OTHER } as u32, nice))
}

pub(super) fn get(pid: i32, param: Option<u64>) -> u64 {
    if param == Some(0) {
        return linux_err(EINVAL);
    }
    let (policy, _) = match attributes(pid) {
        Ok(value) => value,
        Err(error) => return error,
    };
    if let Some(ptr) = param {
        if !handlers::helpers::copy_to_user_bytes(ptr, &[0; 4], 4) {
            return linux_err(EFAULT);
        }
        return 0;
    }
    policy as u64
}

/// sched_attr has the same packed field offsets on both supported ABIs.
/// Copy only the requested prefix, including for the 48-byte v0 layout.
pub(super) fn getattr(pid: i32, ptr: u64, size: u32, flags: u32) -> u64 {
    if ptr == 0 || !(48..=4096).contains(&size) || flags != 0 {
        return linux_err(EINVAL);
    }
    let (policy, nice) = match attributes(pid) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let mut attr = [0u8; 56];
    let length = size.min(attr.len() as u32);
    attr[..4].copy_from_slice(&length.to_ne_bytes());
    attr[4..8].copy_from_slice(&policy.to_ne_bytes());
    attr[16..20].copy_from_slice(&nice.to_ne_bytes());
    // Neither policy applies utilization clamps or deadline reservations.
    attr[52..56].copy_from_slice(&1024u32.to_ne_bytes());
    if !handlers::helpers::copy_to_user_bytes(ptr, &attr[..length as usize], attr.len()) {
        return linux_err(EFAULT);
    }
    0
}
