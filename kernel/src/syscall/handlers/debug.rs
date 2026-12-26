//! System calls of debuggers, and extended thread information.
//!
//! All of them need `CAP_DEBUG`. The work is done in `task::debug`.

use super::helpers::is_valid_user_ptr;
use crate::task::scheduler;

/// Calls 300 to 312, 316 to 319, 333 and 334. `u32::MAX` means failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_debug(call: u32, tid: u32, a: u64, b: u64, c: u64) -> u32 {
    use super::helpers::{copy_to_user_bytes, copy_user_bytes};
    use crate::syscall::*;
    use crate::task::debug;
    use alloc::{string::String, vec, vec::Vec};

    const MAX_COPY: usize = 64 * 1024;
    let status = |ok: bool| if ok { 0 } else { u32::MAX };
    let give = |ptr: u64, data: &[u8]| {
        if copy_to_user_bytes(ptr, data, MAX_COPY) { data.len() as u32 } else { u32::MAX }
    };
    match call {
        SYS_DEBUG_ATTACH => debug::attach(tid).unwrap_or(u32::MAX),
        SYS_DEBUG_DETACH => status(debug::detach(tid)),
        SYS_DEBUG_SUSPEND => status(debug::pause(tid)),
        SYS_DEBUG_RESUME => status(debug::resume(tid, false, a as u32)),
        SYS_DEBUG_SINGLE_STEP => status(debug::resume(tid, true, a as u32)),
        SYS_DEBUG_GET_REGS => debug::registers(tid).map_or(u32::MAX, |r| give(a, bytes_of(&r))),
        SYS_DEBUG_SET_REGS => {
            let size = core::mem::size_of::<debug::Regs>();
            let Some(data) = copy_user_bytes(a, size, size) else { return u32::MAX };
            // Plain integers, any bit pattern is valid.
            let regs = unsafe { data.as_ptr().cast::<debug::Regs>().read_unaligned() };
            status(debug::set_registers(tid, &regs))
        }
        SYS_DEBUG_READ_MEM => {
            let mut data = vec![0; (b as usize).min(MAX_COPY)];
            match debug::memory(tid, a, &mut data, false) {
                Some(0) => 0,
                Some(n) => give(c, &data[..n]),
                None => u32::MAX,
            }
        }
        SYS_DEBUG_WRITE_MEM => {
            let Some(mut data) = copy_user_bytes(c, b as usize, MAX_COPY) else { return u32::MAX };
            debug::memory(tid, a, &mut data, true).map_or(u32::MAX, |n| n as u32)
        }
        SYS_DEBUG_SET_BREAKPOINT => status(debug::set_breakpoint(tid, a)),
        SYS_DEBUG_CLR_BREAKPOINT => status(debug::clear_breakpoint(tid, a)),
        SYS_DEBUG_GET_MEM_MAP => {
            let Some(map) = debug::memory_map(tid, (b as usize).min(MAX_COPY) / 24) else { return u32::MAX };
            let data: Vec<u8> = map.iter().flat_map(|r| [r.0, r.1, r.2]).flat_map(u64::to_le_bytes).collect();
            if data.is_empty() || give(a, &data) != u32::MAX { map.len() as u32 } else { u32::MAX }
        }
        SYS_DEBUG_THREADS => {
            let Some(mut list) = debug::threads(tid) else { return u32::MAX };
            list.truncate((b as usize).min(MAX_COPY) / 8);
            let data: Vec<u8> = list.iter().flat_map(|t| [t.0, t.1]).flat_map(u32::to_le_bytes).collect();
            if data.is_empty() || give(a, &data) != u32::MAX { list.len() as u32 } else { u32::MAX }
        }
        SYS_DEBUG_GET_FPU => debug::fpu(tid).map_or(u32::MAX, |state| give(a, &state)),
        SYS_DEBUG_SET_FPU => {
            let data = copy_user_bytes(a, 512, 512).and_then(|d| <[u8; 512]>::try_from(d).ok());
            status(data.is_some_and(|d| debug::set_fpu(tid, &d)))
        }
        // Name (may be empty) in `a` and `b`, `c` is 1 for a Linux program.
        // With `tid` 1: which program was caught?
        SYS_DEBUG_AWAIT if tid == 1 => debug::awaited(),
        SYS_DEBUG_AWAIT => {
            let name = if b == 0 { Some(Vec::new()) } else { copy_user_bytes(a, b as usize, 31) };
            let Some(name) = name.and_then(|n| String::from_utf8(n).ok()) else { return u32::MAX };
            status(debug::await_program(name, c == 1))
        }
        SYS_DEBUG_RECORD => {
            use debug::record;
            const MOST: usize = 1024 * 1024;
            let data = match a {
                0 | 1 => return status(record::switch(tid, a == 1)),
                2 => record::samples(tid, (c as usize).min(MOST)),
                3 => record::totals(tid),
                4 => record::files(tid).map(String::into_bytes),
                5 => record::names(tid).map(String::into_bytes),
                6 | 7 => record::spans(tid, (c as usize).min(MOST), a == 7),
                8 => record::ended(tid).map(String::into_bytes),
                _ => None,
            };
            let Some(mut data) = data else { return u32::MAX };
            data.truncate(c as usize);
            match data.is_empty() || copy_to_user_bytes(b, &data, MOST) {
                true => data.len() as u32,
                false => u32::MAX,
            }
        }
        // Bit 0 of `c`: on or off, bit 1: reading counts as well.
        SYS_DEBUG_WATCH => status(debug::set_watch(tid, a, b, c & 2 != 0, c & 1 != 0)),
        SYS_DEBUG_WAIT_EVENT => match debug::wait(tid, b as u32) {
            Some(Some(event)) if give(a, bytes_of(&event)) != u32::MAX => event.kind,
            Some(None) => 0,
            _ => u32::MAX,
        },
        _ => u32::MAX,
    }
}

/// For the `repr(C)` structures above, which have no padding.
#[cfg(target_arch = "x86_64")]
fn bytes_of<T>(value: &T) -> &[u8] {
    unsafe { core::slice::from_raw_parts((value as *const T).cast(), core::mem::size_of::<T>()) }
}

// =========================================================================
// SYS_THREAD_INFO_EX (313) — Extended thread information
// =========================================================================

/// Retrieve extended information about a thread: parent_tid, cwd,
/// fd_count, brk, mmap_next, last_cpu, rip, rsp, cr3.
///
/// Returns number of bytes written, or u32::MAX on error.
pub fn sys_thread_info_ex(tid: u32, buf_ptr: u64, size: u32) -> u32 {
    let buf = buf_ptr as u64;

    if !is_valid_user_ptr(buf, size as u64) {
        return u32::MAX;
    }

    scheduler::thread_info_ex(tid, buf, size)
}
