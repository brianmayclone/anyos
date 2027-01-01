//! Win64 disk I/O can finish inline even on FILE_FLAG_OVERLAPPED handles.
//! Preserve the caller's offset, publish the byte count before status, and
//! signal the captured event only after both are visible. No APC is queued.
use super::*;
use crate::syscall::handlers::{self, helpers};
use core::sync::atomic::{fence, Ordering};

pub(super) const READ: u32 = 0x02b9;
pub(super) const WRITE: u32 = 0x02ba;
pub(super) const RESULT: u32 = 0x02bb;
const PENDING: u32 = 0x103;
const END_OF_FILE: u32 = 0xc000_0011;
const IO_DEVICE_ERROR: u32 = 0xc000_0185;
const DISK_FULL: u32 = 0xc000_007f;
const WRITE_PROTECTED: u32 = 0xc000_00a2;
const PIPE_BROKEN: u32 = 0xc000_014b;

fn fail(error: u32) -> u64 {
    write_user_u32(last_error_address(), error);
    0
}

fn status_error(status: u32) -> u32 {
    match status {
        END_OF_FILE => 38,
        0xc000_0054 => 33,
        STATUS_INVALID_HANDLE => 6,
        STATUS_ACCESS_DENIED => 5,
        STATUS_INVALID_PARAMETER => 87,
        STATUS_ACCESS_VIOLATION => 998,
        PENDING => 996,
        0x80000005 => 234,
        0xc0000120 => 995,
        DISK_FULL => 112,
        WRITE_PROTECTED => 19,
        PIPE_BROKEN => 109,
        // FACILITY_NTWIN32: the Win32 error itself
        n if n >> 16 == 0xc007 => n & 0xffff,
        _ => 1117,
    }
}

/// The status for the answer of a failed native read or write, `otherwise`
/// where that answer names no reason a program could act on.
fn failure(answer: u32, otherwise: u32) -> u32 {
    match answer as i32 {
        -5 => IO_DEVICE_ERROR,       // EIO
        -13 => STATUS_ACCESS_DENIED, // EACCES
        -28 => DISK_FULL,            // ENOSPC
        -30 => WRITE_PROTECTED,      // EROFS
        _ => otherwise,
    }
}

/// The position follows from the size, so asking for it waits for earlier
/// writes and reports what became of them.
fn seek_failure(error: crate::fs::vfs::FsError) -> u32 {
    failure(helpers::fs_err(error), STATUS_INVALID_PARAMETER)
}

/// Whether a failed write without a better reason means that the reader is gone.
fn is_output_pipe(fd: u32) -> bool {
    use crate::fs::fd_table::FdKind;
    crate::task::scheduler::current_fd_get(fd)
        .is_some_and(|entry| matches!(entry.kind, FdKind::Tty | FdKind::PipeWrite { .. }))
}

/// A write to a pipe or the console waits until everything is gone. The native
/// call takes a limited piece of it at a time. For a file, a part means that
/// the disk is full.
fn takes_pieces(fd: u32) -> bool {
    use crate::fs::fd_table::FdKind;
    crate::task::scheduler::current_fd_get(fd).is_some_and(|entry| {
        !entry.flags.nonblock
            && matches!(entry.kind, FdKind::Tty | FdKind::PtySlave { .. } | FdKind::PipeWrite { .. } | FdKind::PipeReadWrite { .. })
    })
}

// Windows exposes a DWORD byte count, whereas native read/write return
// errors in the same word and cap each user copy. Split only disk requests,
// under the caller's single position guard and completion record. Test for
// native errors per chunk so a large successful total is never a sentinel.
pub(super) fn transfer_bytes(fd: u32, buffer: u64, len: u32, write: bool, otherwise: u32) -> Result<u32, u32> {
    let mut total = 0;
    let pieces = write && takes_pieces(fd);
    // Ctrl+C ends a read from the console without data.
    if let Some(id) = crt::console_input_id(fd).filter(|_| !write && len != 0) {
        if !super::console_events::Read::begin().wait(id) {
            return Ok(0);
        }
    }
    while total < len {
        let chunk = (len - total).min(MAX_NT_IO_COPY);
        let at = buffer + u64::from(total);
        let n = if write {
            handlers::sys_write(fd, at, chunk)
        } else {
            handlers::sys_read(fd, at, chunk)
        };
        if is_syscall_error(n) || n > chunk {
            if total != 0 {
                return Ok(total);
            }
            let otherwise = if write && is_output_pipe(fd) { PIPE_BROKEN } else { otherwise };
            return Err(failure(n, otherwise));
        }
        total += n;
        if n < chunk && (n == 0 || !pieces) {
            break;
        }
    }
    Ok(total)
}

pub(super) fn transfer(regs: &SyscallRegs, write: bool) -> u64 {
    let (buffer, len, count) = (regs.rdx, regs.r8 as u32, regs.r9);
    if count != 0 && !write_user_u32(count, 0) {
        return fail(998);
    }
    let Some(ov) = stack_arg(regs, 5) else {
        return fail(998);
    };
    if let Some(end) = mailslot::lookup(regs.r10) {
        if ov != 0 { return fail(50) }
        return match mailslot::transfer(end, regs.r10, buffer, len, write) {
            Ok(bytes) if count == 0 || write_user_u32(count, bytes) => 1,
            Ok(_) => fail(998),
            Err(error) => fail(error),
        };
    }
    if let Some(end) = named_pipe::lookup(regs.r10) {
        let event = if ov == 0 {
            None
        } else {
            if !helpers::is_user_range_writable(ov, 32) { return fail(998) }
            match read_user_u64(ov + 24) {
                None => return fail(998),
                Some(0) => None,
                Some(h) => match handles::completion_event(h) {
                    Ok(e) => Some(e),
                    Err(error) => return fail(error),
                },
            }
        };
        let result = if ov == 0 || !end.overlapped {
            end.wait_transfer(buffer, len, write)
        } else {
            end.transfer(buffer, len, write)
        };
        let (bytes, more) = match result {
            Ok(result) => result,
            Err(error) => return fail(error),
        };
        if count != 0 && !write_user_u32(count, bytes) { return fail(998) }
        if ov != 0 && (!write_user_u64(ov + 8, bytes as u64) ||
            !write_user_u64(ov, if more { 0x80000005 } else { 0 })) { return fail(998) }
        if let Some(signal) = event { super::waits::signal(&signal, true); }
        return if more { fail(234) } else { 1 };
    }
    let Some(fd) = map_fd_handle(regs.r10) else {
        return fail(6);
    };
    if len != 0 && buffer == 0 {
        return fail(87);
    }
    let state = sharing::io(fd);
    if state.as_ref().is_some_and(|s| if write { !s.can_write } else { !s.can_read }) || sharing::withheld(fd, if write { 6 } else { 1 }) {
        return fail(5);
    }
    if len > MAX_NT_IO_COPY {
        if state.is_none() || files::regular_file(fd).is_none() {
            return fail(87);
        }
        if !helpers::is_valid_user_ptr(buffer, u64::from(len)) {
            return fail(998);
        }
    }
    if ov == 0 {
        if state.as_ref().is_some_and(|s| s.overlapped) {
            return fail(87);
        }
        let _guard = state.as_ref().map(|s| s.position.lock());
        if len > MAX_NT_IO_COPY && !state.as_ref().is_some_and(|s| {
            sharing::io(fd).is_some_and(|current| alloc::sync::Arc::ptr_eq(&current, s))
        }) {
            return fail(6);
        }
        if let Some(state) = state.as_ref().filter(|s| s.has_ranges()) {
            let Some(id) = files::regular_file(fd) else { return fail(6) };
            let append = write && crate::fs::vfs::get_fd_flags(id).is_ok_and(|f| f.append);
            if let Ok(pos) = crate::fs::vfs::lseek(id, 0, if append { 2 } else { 1 }) {
                if sharing::ranges::denied(state, pos, len, write) {
                    return fail(33);
                }
            }
        }
        let n = match transfer_bytes(fd, buffer, len, write, STATUS_INVALID_HANDLE) {
            Ok(n) => n,
            Err(status) => return fail(status_error(status)),
        };
        return if count == 0 || write_user_u32(count, n) {
            1
        } else {
            fail(998)
        };
    }
    let Some(state) = state else {
        return stream(fd, buffer, len, count, ov, write);
    };
    if !helpers::is_user_range_writable(ov, 32) {
        return fail(998);
    }
    let (Some(offset), Some(h)) = (read_user_u64(ov + 16), read_user_u64(ov + 24)) else {
        return fail(998);
    };
    let append = write && offset == u64::MAX;
    if !append && offset > i64::MAX as u64 - len as u64 {
        return fail(87);
    }
    let event = if h == 0 {
        None
    } else {
        match handles::completion_event(h) {
            Ok(event) => Some(event),
            Err(error) => return fail(error),
        }
    };
    let _guard = state.position.lock();
    let Some(id) = files::regular_file(fd) else {
        return fail(6);
    };
    if !sharing::io(fd).is_some_and(|s| alloc::sync::Arc::ptr_eq(&s, &state)) {
        return fail(6);
    }
    use crate::fs::vfs::lseek;
    let old = match lseek(id, 0, 1) {
        Ok(old) => old,
        Err(error) => return fail(status_error(seek_failure(error))),
    };
    if let Some(ref signal) = event {
        super::waits::signal(&signal, false);
    }
    if !write_user_u64(ov + 8, 0) || !write_user_u64(ov, PENDING as u64) {
        return fail(998);
    }
    let seek = if append || (write && crate::fs::vfs::get_fd_flags(id).is_ok_and(|f| f.append)) {
        lseek(id, 0, 2)
    } else {
        lseek(id, offset as i64, 0)
    };
    let (mut status, n) = if seek.as_ref().is_ok_and(|pos| sharing::ranges::denied(&state, *pos, len, write)) {
        (0xc000_0054, 0)
    } else if let Err(error) = seek {
        (seek_failure(error), 0)
    } else {
        match transfer_bytes(fd, buffer, len, write, IO_DEVICE_ERROR) {
            Err(status) => (status, 0),
            Ok(0) if !write && len != 0 && state.overlapped => (END_OF_FILE, 0),
            Ok(n) => (STATUS_SUCCESS, n),
        }
    };
    if state.overlapped && lseek(id, old as i64, 0).is_err() {
        status = IO_DEVICE_ERROR;
    }
    if !write_user_u64(ov + 8, n as u64) || (count != 0 && !write_user_u32(count, n)) {
        status = STATUS_ACCESS_VIOLATION;
    }
    fence(Ordering::Release);
    if !write_user_u64(ov, status as u64) {
        status = STATUS_ACCESS_VIOLATION;
    }
    if let Some(signal) = event {
        super::waits::signal(&signal, true);
    }
    if status == STATUS_SUCCESS {
        1
    } else {
        fail(status_error(status))
    }
}

/// `NtReadFile` and `NtWriteFile`. They finish before they return, also on an
/// overlapped handle. No APC is queued.
pub(super) fn native(regs: &SyscallRegs, handle: u64, event: u64, write: bool) -> u32 {
    let io_status = stack_arg(regs, 5).unwrap_or(0);
    let (Some(buffer), Some(len), Some(offset)) =
        (stack_arg(regs, 6), stack_arg(regs, 7), stack_arg(regs, 8)) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let len = len as u32;
    let Some(fd) = map_fd_handle(handle) else {
        return STATUS_INVALID_HANDLE;
    };
    let state = sharing::io(fd);
    if sharing::withheld(fd, if write { 6 } else { 1 })
        || state.as_ref().is_some_and(|s| if write { !s.can_write } else { !s.can_read })
    {
        return STATUS_ACCESS_DENIED;
    }
    // A file takes any size, in parts. The whole buffer is checked first, so
    // that no part of a bad request reaches the file.
    if len > MAX_NT_IO_COPY {
        if state.is_none() || files::regular_file(fd).is_none() {
            return STATUS_INVALID_PARAMETER;
        }
        if !helpers::is_valid_user_ptr(buffer, u64::from(len)) {
            return STATUS_ACCESS_VIOLATION;
        }
    }
    let offset = match offset {
        0 => None,
        at => match read_user_u64(at) {
            Some(at) => Some(at as i64),
            None => return STATUS_ACCESS_VIOLATION,
        },
    };
    let signal = match event {
        0 => None,
        h => match handles::completion_event(h) {
            Ok(signal) => Some(signal),
            Err(5) => return STATUS_ACCESS_DENIED,
            Err(_) => return STATUS_INVALID_HANDLE,
        },
    };
    if let Some(ref signal) = signal {
        super::waits::signal(&signal, false);
    }
    let result = match files::regular_file(fd) {
        Some(id) => native_file(fd, id, state.as_ref(), offset, buffer, len, write),
        None => transfer_bytes(fd, buffer, len, write, STATUS_INVALID_HANDLE),
    };
    let (status, n) = match result {
        Ok(n) => (STATUS_SUCCESS, n),
        Err(status) => (status, 0),
    };
    write_io_status(io_status, status, n as u64);
    fence(Ordering::Release);
    if let Some(signal) = signal {
        super::waits::signal(&signal, true);
    }
    status
}

fn native_file(
    fd: u32, id: u32, state: Option<&alloc::sync::Arc<sharing::FileIo>>,
    offset: Option<i64>, buffer: u64, len: u32, write: bool,
) -> Result<u32, u32> {
    use crate::fs::vfs::{get_fd_flags, lseek};
    // Every transfer of this open file moves its cursor under one guard.
    let _guard = state.map(|s| s.position.lock());
    let seek = |distance, whence| lseek(id, distance, whence).map_err(seek_failure);
    let old = seek(0, 1)?;
    let start = match offset {
        _ if write && get_fd_flags(id).is_ok_and(|f| f.append) => seek(0, 2)?,
        None | Some(-2) => old, // FILE_USE_FILE_POINTER_POSITION
        Some(-1) if write => seek(0, 2)?, // FILE_WRITE_TO_END_OF_FILE
        Some(at) if at >= 0 => seek(at, 0)?,
        Some(_) => return Err(STATUS_INVALID_PARAMETER),
    };
    let result = if state.is_some_and(|s| s.has_ranges() && sharing::ranges::denied(s, start, len, write)) {
        Err(0xc000_0054) // STATUS_FILE_LOCK_CONFLICT
    } else {
        match transfer_bytes(fd, buffer, len, write, STATUS_INVALID_HANDLE) {
            Err(status) => Err(status),
            Ok(0) if !write && len != 0 => Err(END_OF_FILE),
            Ok(n) => Ok(n),
        }
    };
    // An overlapped handle has no cursor that a positioned transfer moves.
    if result.is_err() || (offset.is_some() && state.is_some_and(|s| s.overlapped)) {
        seek(old as i64, 0)?;
    }
    result
}

/// An OVERLAPPED on a synchronous pipe, console or null device: the offset
/// has no meaning, the call waits and then completes the record.
fn stream(fd: u32, buffer: u64, len: u32, count: u64, ov: u64, write: bool) -> u64 {
    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else { return fail(6) };
    if !helpers::is_user_range_writable(ov, 32) {
        return fail(998);
    }
    let event = match read_user_u64(ov + 24) {
        None => return fail(998),
        Some(0) => None,
        Some(h) => match handles::completion_event(h) {
            Ok(event) => Some(event),
            Err(error) => return fail(error),
        },
    };
    if let Some(ref signal) = event {
        super::waits::signal(&signal, false);
    }
    let (status, n) = match transfer_bytes(fd, buffer, len, write, IO_DEVICE_ERROR) {
        Err(status) => (status, 0),
        Ok(0) if !write && len != 0 => match entry.kind {
            crate::fs::fd_table::FdKind::PipeRead { .. } => (PIPE_BROKEN, 0),
            crate::fs::fd_table::FdKind::File { .. } => (END_OF_FILE, 0),
            _ => (STATUS_SUCCESS, 0),
        },
        Ok(n) => (STATUS_SUCCESS, n),
    };
    if !write_user_u64(ov + 8, n as u64) || (count != 0 && !write_user_u32(count, n)) {
        return fail(998);
    }
    fence(Ordering::Release);
    if !write_user_u64(ov, status as u64) {
        return fail(998);
    }
    if let Some(signal) = event {
        super::waits::signal(&signal, true);
    }
    if status == STATUS_SUCCESS { 1 } else { fail(status_error(status)) }
}

pub(super) fn result(handle: u64, ov: u64, out: u64, wait: bool) -> u64 {
    if named_pipe::lookup(handle).is_none() && map_fd_handle(handle)
        .and_then(files::regular_file)
        .is_none()
    {
        return fail(6);
    }
    if !helpers::is_user_range_accessible(ov, 32) || out == 0 {
        return fail(87);
    }
    let Some(mut status) = read_user_u32(ov) else {
        return fail(998);
    };
    if status == PENDING && wait {
        let Some(event) = read_user_u64(ov + 24) else {
            return fail(998);
        };
        if event & !3 == 0 {
            // Windows signals the file object itself, so watch the status. It
            // is written before the pipe is signaled.
            let pipe = named_pipe::lookup(handle);
            let places = [pipe.as_ref().map_or(0, |end| alloc::sync::Arc::as_ptr(end) as usize)];
            let sleeper = super::waits::Sleeper::new(&places);
            loop {
                sleeper.look();
                status = match read_user_u32(ov) {
                    Some(status) => status,
                    None => return fail(998),
                };
                if status != PENDING {
                    break;
                }
                if crate::task::scheduler::user_retirement_requested() {
                    return fail(995);
                }
                sleeper.rest(if pipe.is_some() { super::waits::CHECK } else { 1 });
            }
        } else {
            if !matches!(handles::lookup(event), Some(handles::Object::Event { .. })) {
                return fail(6);
            }
            if super::waits::wait(event, u32::MAX) != 0 {
                return 0;
            }
            let Some(completed) = read_user_u32(ov) else {
                return fail(998);
            };
            status = completed;
        }
    }
    fence(Ordering::Acquire);
    if status == PENDING {
        return fail(status_error(status));
    }
    let Some(n) = read_user_u32(ov + 8) else {
        return fail(998);
    };
    if !write_user_u32(out, n) {
        return fail(998);
    }
    // The count also belongs to a partial result, as for ERROR_MORE_DATA.
    if status == STATUS_SUCCESS { 1 } else { fail(status_error(status)) }
}

pub(super) fn flush(handle: u64) -> u64 {
    if let Some(end) = super::named_pipe::lookup(handle) {
        return end.drain().map_or_else(fail, |()| 1);
    }
    let Some(fd) = map_fd_handle(handle) else {
        return fail(6);
    };
    let Some(state) = sharing::io(fd) else {
        return fail(6);
    };
    if !state.can_write || sharing::withheld(fd, 6) {
        return fail(5);
    }
    let _guard = state.position.lock();
    if !sharing::io(fd).is_some_and(|s| alloc::sync::Arc::ptr_eq(&s, &state))
        || files::regular_file(fd).is_none()
    {
        return fail(6);
    }
    if handlers::sys_fsync(fd) != 0 {
        return fail(1117);
    }
    1
}
