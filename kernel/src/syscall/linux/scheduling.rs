//! Linux non-real-time scheduling. Both ABIs use a single signed int
//! for sched_param. The native scheduler owns the per-thread policy.
use super::*;
use crate::task::abi::LINUX_MAX_USER_PRIORITY;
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
    match target(pid) {
        Ok(tid) => set_policy(tid, policy, priority),
        Err(errno) => linux_err(errno),
    }
}

fn set_policy(tid: u32, policy: Option<i32>, priority: i32) -> u64 {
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

/// Nice values of Linux and macOS programs. 0 is the priority that they start
/// with, the same as that of native programs, and nothing is above it.
pub(super) fn native_priority(nice: i32) -> u8 {
    if nice <= 0 {
        return LINUX_MAX_USER_PRIORITY;
    }
    (80 - nice).clamp(1, i32::from(LINUX_MAX_USER_PRIORITY)) as u8
}

fn nice(priority: u8) -> i32 {
    (80 - i32::from(priority)).clamp(0, 19)
}

fn attributes(pid: i32) -> Result<(u32, i32), u64> {
    let tid = target(pid).map_err(linux_err)?;
    let (batch, priority) = scheduler::linux_schedule(tid, LinuxSchedule::Query).map_err(failure)?;
    Ok((if batch { BATCH } else { OTHER } as u32, nice(priority)))
}

/// The native scheduler considers rotating runnable threads every timer tick.
/// This reports the nominal interval even for OTHER and BATCH.
pub(super) fn interval(pid: i32, dest: u64, time32: bool) -> u64 {
    if let Err(error) = attributes(pid) {
        return error;
    }
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let ns = 1_000_000_000u64.div_ceil(hz);
    let mut bytes = [0u8; 16];
    let width = if time32 { 4 } else { 8 };
    bytes[..width].copy_from_slice(&(ns / 1_000_000_000).to_ne_bytes()[..width]);
    bytes[width..2 * width].copy_from_slice(&(ns % 1_000_000_000).to_ne_bytes()[..width]);
    if handlers::helpers::copy_to_user_bytes(dest, &bytes[..2 * width], 16) {
        0
    } else {
        linux_err(EFAULT)
    }
}

/// LXE has no per-thread I/O priority override. A live Linux task therefore
/// reports IOPRIO_CLASS_NONE with data zero, independent of CPU nice values.
pub(super) fn ioprio_get(which: i32, who: i32) -> u64 {
    match which {
        1 if who < 0 => linux_err(ESRCH),
        1 => attributes(who).map_or_else(|error| error, |_| 0),
        // Process groups and users require aggregation across tasks.
        2 | 3 => linux_err(ENOSYS),
        _ => linux_err(EINVAL),
    }
}

/// The raw call returns 1 to 40, as a value below 0 would be an error.
pub(super) fn getpriority(which: u64, who: i32) -> u64 {
    match which {
        0 => attributes(who).map_or_else(|error| error, |(_, nice)| (20 - nice) as u64),
        // A process group or a user, of which only the caller counts here.
        1 | 2 => attributes(0).map_or_else(|error| error, |(_, nice)| (20 - nice) as u64),
        _ => linux_err(EINVAL),
    }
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

/// GLib passes on the values of `getattr` to the threads it creates.
pub(super) fn setattr(pid: i32, ptr: u64, flags: u32) -> u64 {
    const RESET_ON_FORK: u64 = 1;
    const KEEP_POLICY: u64 = 8;
    const KEEP_PARAMS: u64 = 0x10;
    const E2BIG: i32 = 7;
    if ptr == 0 || pid < 0 || flags != 0 {
        return linux_err(EINVAL);
    }
    let Some(size) = handlers::helpers::copy_user_bytes(ptr, 4, 4) else { return linux_err(EFAULT) };
    let size = match u32::from_ne_bytes(size[..4].try_into().unwrap()) {
        0 => 48,
        size => size,
    };
    if !(48..=4096).contains(&size) {
        return linux_err(E2BIG);
    }
    let Some(attr) = handlers::helpers::copy_user_bytes(ptr, size as usize, 4096) else { return linux_err(EFAULT) };
    if attr.iter().skip(56).any(|&byte| byte != 0) {
        return linux_err(E2BIG);
    }
    let word = |at: usize| u32::from_ne_bytes(attr[at..at + 4].try_into().unwrap());
    let options = u64::from(word(8)) | u64::from(word(12)) << 32;
    // The policies here are all inherited. Utilization clamps do not exist.
    if options & !(RESET_ON_FORK | KEEP_POLICY | KEEP_PARAMS) != 0 {
        return linux_err(if options & !0x7f != 0 { EINVAL } else { EOPNOTSUPP });
    }
    let (tid, (current, nice)) = match (target(pid), attributes(pid)) {
        (Ok(tid), Ok(value)) => (tid, value),
        (Err(errno), _) => return linux_err(errno),
        (_, Err(error)) => return error,
    };
    let policy = if options & KEEP_POLICY != 0 { current as i32 } else { word(4) as i32 };
    let keep = options & KEEP_PARAMS != 0;
    let result = set_policy(tid, Some(policy), if keep { 0 } else { word(20) as i32 });
    let wanted = (word(16) as i32).clamp(-20, 19);
    if result == 0 && !keep && wanted != nice {
        return linux_setpriority(0, pid, wanted);
    }
    result
}
