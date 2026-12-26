//! Priority class and power throttling of processes. Threads keep their distance to the class.

use super::{current_process_pd, handles, threads, last_error_address, write_user_u32, WxeProcessState, WXE_PROCESSES};
use crate::syscall::handlers::helpers;
use crate::task::scheduler;
use alloc::vec::Vec;

pub(super) const CLASS: u32 = 0x031f;

const SET_INFORMATION: u32 = 0x200;
const LIMITED_QUERY: u32 = 0x1000;
const CLASSES: [(u32, i8); 4] = [(0x40, -4), (0x4000, -2), (0x20, 0), (0x8000, 2)];

/// Boost of a new process from the bits of its start mode. Without a request
/// it is normal, or a lower class of the creator.
pub(super) fn of_child(mode: u32, creator: i8) -> i8 {
    match (mode & 8 != 0, mode >> 16 & 3) {
        (true, _) => 2,
        (_, 1) => -4,
        (_, 2) => -2,
        (_, 3) => 0,
        _ => creator.min(0),
    }
}

/// Query (`wanted` is 0) or change the class of a process. Returns the class
/// now in force, 0 on failure.
pub(super) fn class(handle: u64, wanted: u32) -> u64 {
    run(handle, wanted).map_or_else(fail, u64::from)
}

fn fail(error: u32) -> u64 {
    write_user_u32(last_error_address(), error);
    0
}

/// Query or set the PROCESS_POWER_THROTTLING_STATE at `data`.
pub(super) fn throttling(handle: u64, data: u64, set: bool) -> u64 {
    throttle(handle, data, set).map_or_else(fail, |()| 1)
}

fn throttle(handle: u64, data: u64, set: bool) -> Result<(), u32> {
    const EXECUTION_SPEED: u32 = 1;
    // WXE never changes the timer resolution for one program, so there is
    // nothing to ignore. The wish is only kept.
    const IGNORE_TIMER_RESOLUTION: u32 = 4;
    let wanted = if set {
        let bytes = helpers::copy_user_bytes(data, 12, 12).ok_or(998u32)?;
        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let (control, state) = (word(4), word(8));
        if word(0) != 1 || control & !(EXECUTION_SPEED | IGNORE_TIMER_RESOLUTION) != 0 || state & !control != 0 {
            return Err(87);
        }
        Some([control, state])
    } else {
        None
    };
    let target = target(handle, if set { SET_INFORMATION } else { LIMITED_QUERY })?;
    let (pd, masks) = with_process(target, |p| {
        if let Some(masks) = wanted {
            p.throttling = masks;
        }
        (p.pd, p.throttling)
    })?;
    if set {
        let eco = (masks[0] & EXECUTION_SPEED != 0).then_some(masks[1] & EXECUTION_SPEED != 0);
        scheduler::windows_process_power(pd, eco);
        return Ok(());
    }
    let mut bytes = [0u8; 12];
    for (out, word) in bytes.chunks_exact_mut(4).zip([1, masks[0], masks[1]]) {
        out.copy_from_slice(&word.to_le_bytes());
    }
    helpers::copy_to_user_bytes(data, &bytes, 12).then_some(()).ok_or(998)
}

/// Process id behind a handle, `None` for the caller itself.
fn target(handle: u64, right: u32) -> Result<Option<u32>, u32> {
    if handle == u64::MAX { Ok(None) } else { handles::first_thread(handle, right).map(Some) }
}

fn with_process<T>(target: Option<u32>, f: impl FnOnce(&mut WxeProcessState) -> T) -> Result<T, u32> {
    let own = current_process_pd();
    let mut table = WXE_PROCESSES.lock();
    table.iter_mut().find(|p| match target {
        Some(pid) => p.identity.is_some_and(|(id, _)| id == pid),
        None => Some(p.pd) == own,
    }).map(f).ok_or(6)
}

fn run(handle: u64, wanted: u32) -> Result<u32, u32> {
    let boost = match CLASSES.iter().find(|&&(class, _)| class == wanted) {
        Some(&(_, boost)) => Some(boost),
        None if wanted == 0 => None,
        // HIGH and REALTIME could keep the desktop from running.
        None if matches!(wanted, 0x80 | 0x100) => return Err(50),
        None => return Err(87),
    };
    let class_of = |boost: i8| CLASSES.iter().find(|&&(_, b)| b == boost).map_or(0x20, |&(class, _)| class);
    if boost.is_none() {
        if let Some(last) = handles::last_boost(handle) {
            return Ok(class_of(last));
        }
    }
    let right = if boost.is_some() { SET_INFORMATION } else { LIMITED_QUERY };
    let found = target(handle, right).and_then(|target| with_process(target, |process| {
        let before = process.boost;
        process.boost = boost.unwrap_or(before);
        let first = process.identity.map(|(pid, _)| pid);
        (process.pd, before, first.into_iter().chain(process.workers.worker_ids()).collect::<Vec<_>>())
    }));
    let (pd, before, ids) = match found {
        Ok(found) => found,
        // It may have ended just now.
        Err(error) if boost.is_none() => return handles::last_boost(handle).map(class_of).ok_or(error),
        Err(error) => return Err(error),
    };
    if boost.is_none_or(|boost| boost == before) {
        return Ok(class_of(before));
    }
    // IDLE and TIME_CRITICAL threads have the same place in every class.
    // Scheduler operations must run outside the process table lock.
    let normal = i32::from(threads::NORMAL_PRIORITY);
    let base = normal + i32::from(boost.unwrap_or(before));
    for tid in ids {
        if scheduler::thread_page_directory(tid).map(|p| p.as_u64()) != Some(pd) {
            continue;
        }
        let Some(old) = scheduler::thread_priority(tid) else { continue };
        let relative = i32::from(old) - normal - i32::from(before);
        if (-2..=2).contains(&relative) {
            scheduler::set_thread_priority(tid, (base + relative) as u8);
        }
    }
    Ok(wanted)
}
