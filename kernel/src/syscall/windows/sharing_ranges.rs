//! Byte ranges belong to the WXE open description. Closing the handle or
//! removing the process releases its ranges along with the sharing reservation.
use super::*;
use core::sync::atomic::Ordering;

pub(in crate::syscall::windows) const LOCK: u32 = 0x02c6;
pub(in crate::syscall::windows) const UNLOCK: u32 = 0x02c7;
pub(in crate::syscall::windows) const LOCK_EX: u32 = 0x02c8;
pub(in crate::syscall::windows) const UNLOCK_EX: u32 = 0x02c9;

pub(super) struct Range {
    start: u64,
    end: u64,
    exclusive: bool,
}

impl Range {
    fn overlaps(&self, start: u64, end: u64) -> bool {
        start < self.end && self.start < end
    }
}

fn change(pd: u64, state: &Arc<FileIo>, range: Range, unlock: bool) -> Result<(), u32> {
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter().position(|p| p.pd == pd).ok_or(6u32)?;
    let files = &table[process].open_files;
    let slot = files
        .iter()
        .position(|entry| {
            entry.as_ref().is_some_and(|f| {
                f.fd.is_some() && f.io.as_ref().is_some_and(|s| Arc::ptr_eq(s, state))
            })
        })
        .ok_or(6u32)?;
    let owner = files[slot].as_ref().unwrap();
    if owner.access & (READ | WRITE) == 0 {
        return Err(5);
    }
    if !unlock {
        for other in table.iter().flat_map(|p| p.open_files.iter().flatten()) {
            if other.ranges.is_empty() || !Arc::ptr_eq(&other.range_count, &state.range_count) {
                continue;
            }
            for lock in &other.ranges {
                if lock.overlaps(range.start, range.end)
                    && (range.exclusive || lock.exclusive)
                    && !(core::ptr::eq(other, owner)
                        && !range.exclusive
                        && lock.start == range.start
                        && lock.end == range.end)
                {
                    return Err(33);
                }
            }
        }
    }
    let ranges = &mut table[process].open_files[slot].as_mut().unwrap().ranges;
    if unlock {
        let i = ranges
            .iter()
            .rposition(|r| r.start == range.start && r.end == range.end)
            .ok_or(158u32)?;
        ranges.remove(i);
        state.range_count.fetch_sub(1, Ordering::Release);
    } else {
        ranges.try_reserve(1).map_err(|_| 8u32)?;
        ranges.push(range);
        state.range_count.fetch_add(1, Ordering::Release);
    }
    Ok(())
}

pub(in crate::syscall::windows) fn denied(
    state: &Arc<FileIo>,
    start: u64,
    len: impl Into<u64>,
    write: bool,
) -> bool {
    conflicts(state, start, len.into(), if write { Access::Write } else { Access::Read })
}

enum Access {
    Read,
    Write,
    Extend,
}

pub(in crate::syscall::windows) fn resize_denied(
    state: &Arc<FileIo>, size: u64, new_size: u64,
) -> bool {
    // Growing EOF does not overwrite existing data. A process can hold
    // beyond-EOF locks on multiple handles while sizing a WAL index.
    // Keep other processes' ranges protected and check shrink as a write.
    let access = if new_size > size { Access::Extend } else { Access::Write };
    conflicts(state, size.min(new_size), size.abs_diff(new_size), access)
}

fn conflicts(state: &Arc<FileIo>, start: u64, len: u64, access: Access) -> bool {
    if len == 0 || !state.has_ranges() {
        return false;
    }
    let table = WXE_PROCESSES.lock();
    let entries = || table.iter().flat_map(|p| {
        p.open_files.iter().flatten().map(move |f| (p.pd, f))
    });
    let own = |f: &Open| f.io.as_ref().is_some_and(|s| Arc::ptr_eq(s, state));
    let Some((owner_pd, owner)) = entries().find(|(_, f)| own(f)) else {
        return true;
    };
    let denied = entries().any(|(pd, f)| {
        !f.ranges.is_empty()
            && Arc::ptr_eq(&f.range_count, &owner.range_count)
            && f.ranges.iter().any(|r| {
                r.overlaps(start, start.saturating_add(len))
                    && match access {
                        Access::Read => r.exclusive && !own(f),
                        Access::Write => !r.exclusive || !own(f),
                        Access::Extend => pd != owner_pd,
                    }
            })
    });
    denied
}

fn pair(lo: u64, hi: u64) -> u64 {
    lo as u32 as u64 | (hi << 32)
}

fn request(regs: &SyscallRegs, nr: u32) -> Result<(), u32> {
    let fd = map_fd_handle(regs.r10).ok_or(6u32)?;
    let pd = current_process_pd().ok_or(6u32)?;
    let state = io(fd).ok_or(6u32)?;
    let arg = |i| stack_arg(regs, i).ok_or(998u32);
    let unlock = matches!(nr, UNLOCK | UNLOCK_EX);
    let (flags, len, ov) = match nr {
        LOCK_EX if regs.r8 as u32 == 0 => (regs.rdx as u32, pair(regs.r9, arg(5)?), arg(6)?),
        UNLOCK_EX if regs.rdx as u32 == 0 => (0, pair(regs.r8, regs.r9), arg(5)?),
        LOCK | UNLOCK => (3, pair(regs.r9, arg(5)?), 0),
        _ => return Err(87),
    };
    if flags & !3 != 0 || len == 0 || (ov == 0 && matches!(nr, LOCK_EX | UNLOCK_EX)) {
        return Err(87);
    }
    let mut signal = None;
    let start = if ov == 0 {
        pair(regs.rdx, regs.r8)
    } else {
        if !crate::syscall::handlers::helpers::is_user_range_writable(ov, 32) {
            return Err(998);
        }
        let h = read_user_u64(ov + 24).ok_or(998u32)?;
        if h != 0 {
            signal = Some(handles::completion_event(h)?);
        }
        read_user_u64(ov + 16).ok_or(998u32)?
    };
    let end = start.checked_add(len).ok_or(87u32)?;
    loop {
        match change(
            pd,
            &state,
            Range {
                start,
                end,
                exclusive: flags & 2 != 0,
            },
            unlock,
        ) {
            Err(33) if flags & 1 == 0 && !state.overlapped => {
                if crate::task::scheduler::user_retirement_requested() {
                    return Err(995); // ERROR_OPERATION_ABORTED
                }
                crate::syscall::handlers::sys_sleep(2)
            }
            result => {
                result?;
                break;
            }
        };
    }
    if ov != 0 {
        write_user_u64(ov + 8, 0);
        write_user_u64(ov, 0);
        if let Some(event) = signal {
            crate::syscall::windows::waits::signal(&event, true);
        }
    }
    Ok(())
}

pub(in crate::syscall::windows) fn dispatch(regs: &SyscallRegs, nr: u32) -> u64 {
    match request(regs, nr) {
        Ok(()) => 1,
        Err(error) => {
            write_user_u32(last_error_address(), error);
            0
        }
    }
}
