use super::*;
use crate::task::scheduler::{current_fd_duplicate, DupError, DupTarget};
use alloc::vec::Vec;
mod packet_pipe;

const LINUX_COPY_CHUNK: usize = 16 * 1024;
const LINUX_WRITEV_COALESCE_MAX: usize = 128 * 1024;
static TIOCL_VESA_BLANK_MODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static TIOCL_KMSG_REDIRECT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static TIOCL_BLANKED_CONSOLE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

pub(super) fn linux_close(fd: u64) -> u64 {
    let tid = crate::task::scheduler::current_tid();
    if fd > i32::MAX as u64 {
        crate::serial_verbose_println!("lxe linux close: tid={} fd={:#x} -> EBADF", tid, fd);
        return linux_err(EBADF);
    }

    let fd_u32 = fd as u32;
    if !super::trace::enabled() && !inotify::active() {
        return match handlers::sys_close_with_kind(fd_u32).0 {
            u32::MAX => linux_err(EBADF),
            ret => anyos_u32_ret(ret),
        };
    }
    let before_path =
        crate::task::scheduler::current_fd_get(fd_u32).and_then(|entry| match entry.kind {
            crate::fs::fd_table::FdKind::File { global_id } => {
                crate::fs::vfs::get_fd_path(global_id).ok()
            }
            _ => None,
        });
    let close_event = if inotify::active() {
        crate::task::scheduler::current_fd_get(fd_u32).and_then(|entry| match entry.kind {
            crate::fs::fd_table::FdKind::File { global_id } => {
                crate::fs::vfs::get_fd_flags(global_id).ok().map(|flags| {
                    if flags.write { inotify::CLOSE_WRITE } else { inotify::CLOSE_NOWRITE }
                })
            }
            _ => None,
        })
    } else {
        None
    };
    let (ret, closed_kind) = handlers::sys_close_with_kind(fd_u32);
    if let (0, Some(path), Some(mask)) = (ret, before_path.as_ref(), close_event) {
        inotify::notify(path, mask);
    }
    if !super::trace::enabled() {
        return if ret == u32::MAX { linux_err(EBADF) } else { anyos_u32_ret(ret) };
    }
    let linux_ret = match ret {
        0 => 0,
        u32::MAX => linux_err(EBADF),
        ret => anyos_u32_ret(ret),
    };
    match closed_kind {
        Some(crate::fs::fd_table::FdKind::File { global_id }) => {
            if let Some(path) = before_path {
                crate::serial_verbose_println!(
                    "lxe linux close: tid={} fd={} file global={} path='{}' -> {:#x}",
                    tid,
                    fd_u32,
                    global_id,
                    path,
                    linux_ret
                );
            } else {
                crate::serial_verbose_println!(
                    "lxe linux close: tid={} fd={} file global={} -> {:#x}",
                    tid,
                    fd_u32,
                    global_id,
                    linux_ret
                );
            }
        }
        Some(kind) => {
            crate::serial_verbose_println!(
                "lxe linux close: tid={} fd={} kind={:?} -> {:#x}",
                tid,
                fd_u32,
                kind,
                linux_ret
            );
        }
        None => {
            crate::serial_verbose_println!(
                "lxe linux close: tid={} fd={} missing -> {:#x}",
                tid,
                fd_u32,
                linux_ret
            );
        }
    }
    linux_ret
}

pub(super) fn linux_close_range(first: u32, last: u32, flags: u32) -> u64 {
    use crate::task::scheduler;
    const UNSHARE: u32 = 1 << 1;
    const CLOEXEC: u32 = 1 << 2;
    if first > last || flags & !(UNSHARE | CLOEXEC) != 0 {
        return linux_err(EINVAL);
    }
    // Never close descriptors in a peer's table on an unshare request.
    // A private table already has the desired ownership.
    if flags & UNSHARE != 0 && !scheduler::current_fd_table_is_private() {
        return linux_err(EOPNOTSUPP);
    }
    let last = last.min((scheduler::current_fd_end() as u32).saturating_sub(1));
    if first > last {
        return 0;
    }
    if flags & CLOEXEC != 0 {
        scheduler::current_fd_mark_cloexec(first as usize, last as usize);
    } else {
        // Use the ordinary close path for reference counts and notifications.
        // Linux ignores holes and individual close errors in this operation.
        for fd in first..=last {
            let _ = linux_close(fd as u64);
        }
    }
    0
}

fn duplicate(fd: u32, target: DupTarget, cloexec: bool) -> u64 {
    match current_fd_duplicate(fd, target, cloexec) {
        Ok(fd) => fd as u64,
        Err(DupError::BadFd) => linux_err(EBADF),
        Err(DupError::Full) => linux_err(EMFILE),
    }
}

pub(super) fn linux_dup(fd: u64) -> u64 {
    if fd > i32::MAX as u64 {
        return linux_err(EBADF);
    }
    duplicate(fd as u32, DupTarget::AtLeast(0), false)
}

pub(super) fn linux_dup2(old_fd: u64, new_fd: u64) -> u64 {
    if old_fd > i32::MAX as u64 || new_fd > i32::MAX as u64 {
        return linux_err(EBADF);
    }
    duplicate(old_fd as u32, DupTarget::Exact(new_fd as u32), false)
}

pub(super) fn linux_dup3(old_fd: u64, new_fd: u64, flags: u64) -> u64 {
    const O_CLOEXEC: u64 = 0o2000000;
    if flags & !O_CLOEXEC != 0 || old_fd == new_fd {
        return linux_err(EINVAL);
    }
    if old_fd > i32::MAX as u64 || new_fd > i32::MAX as u64 {
        return linux_err(EBADF);
    }
    duplicate(old_fd as u32, DupTarget::Exact(new_fd as u32), flags & O_CLOEXEC != 0)
}

pub(super) const MFD_NOEXEC_SEAL: u32 = 8;

pub(super) fn linux_memfd_create(name: u64, flags: u32) -> u64 {
    #[cfg(not(target_arch = "x86_64"))]
    return linux_err(ENOSYS);
    #[cfg(target_arch = "x86_64")]
    {
        use crate::fs::{fd_table::{FdFlags, FdKind}, vfs};
        const MFD_CLOEXEC: u32 = 1;
        const MFD_ALLOW_SEALING: u32 = 2;
        if flags & !(MFD_CLOEXEC | MFD_ALLOW_SEALING | MFD_NOEXEC_SEAL) != 0 {
            return linux_err(EINVAL);
        }
        let Some(name) = handlers::helpers::read_user_str_safe(name) else { return linux_err(EFAULT) };
        if name.len() > 249 { return linux_err(EINVAL); }
        let global_id = match vfs::shm::create_memfd(name, flags & MFD_ALLOW_SEALING != 0, flags & MFD_NOEXEC_SEAL != 0) {
            Ok(id) => id,
            Err(error) => return linux_fs_err(error),
        };
        let bits = FdFlags { cloexec: flags & MFD_CLOEXEC != 0, nonblock: false };
        match crate::task::scheduler::current_fd_alloc_flags(FdKind::File { global_id }, bits) {
            Some(fd) => fd as u64,
            None => {
                vfs::decref(global_id);
                linux_err(24)
            }
        }
    }
}

pub(super) fn linux_fcntl(fd: u32, cmd: u32, arg: u64) -> u64 {
    const F_GETFL: u32 = 3;
    const F_SETFL: u32 = 4;
    const F_GETLK: u32 = 5;
    const F_SETLK: u32 = 6;
    const F_SETLKW: u32 = 7;
    match cmd {
        0 | 1030 => { // F_DUPFD, F_DUPFD_CLOEXEC
            if crate::task::scheduler::current_fd_get(fd).is_none() { return linux_err(EBADF); }
            if arg as u32 as usize >= crate::task::scheduler::current_fd_limits().0 { return linux_err(EINVAL); }
            duplicate(fd, DupTarget::AtLeast(arg as u32), cmd == 1030)
        }
        F_GETFL => linux_fcntl_getfl(fd),
        // F_SETOWN. No SIGIO is sent here, as with O_ASYNC. Servers such as
        // nginx set it for their workers, which wait with epoll anyway.
        8 if linux_fd_is_socket(fd) => 0,
        1031 | 1032 => { // F_SETPIPE_SZ, F_GETPIPE_SZ
            use crate::{fs::fd_table::FdKind, ipc::anon_pipe};
            let Some(entry) = crate::task::scheduler::current_fd_get(fd) else { return linux_err(EBADF) };
            let (FdKind::PipeRead { pipe_id } | FdKind::PipeWrite { pipe_id } | FdKind::PipeReadWrite { pipe_id }) = entry.kind
                else { return linux_err(EBADF) };
            if cmd == 1032 || anon_pipe::packet_mode(pipe_id) {
                return anon_pipe::capacity(pipe_id).map_or_else(|| linux_err(EBADF), u64::from);
            }
            if arg as u32 > i32::MAX as u32 { return linux_err(EINVAL); }
            anon_pipe::set_capacity(pipe_id, arg as u32 as usize).map_or_else(|| linux_err(16), u64::from) // EBUSY
        }
        #[cfg(target_arch = "x86_64")]
        1033 | 1034 => {
            let id = match linux_file_global_id(fd) {
                Ok(id) => id,
                Err(errno) => return linux_err(errno),
            };
            let Some((file, flags)) = crate::fs::vfs::shm::get(id) else { return linux_err(EINVAL) };
            let add = (cmd == 1033).then_some(arg as u32);
            if add.is_some() && !flags.write { return linux_err(EPERM); }
            // waitpid can complete before the reaper has unmapped a
            // child's last shared pages. Retry only while pins remain,
            // dropping all object locks before sleeping. A live mapping
            // still blocks the seal, and every attempt is all-or-nothing.
            let mut result = file.seals(add);
            for delay in [1, 2, 4, 8, 16] {
                if !matches!(result, Err(crate::fs::vfs::FsError::Busy)) { break; }
                handlers::sys_sleep(delay);
                result = file.seals(add);
            }
            result.map_or_else(linux_fs_err, u64::from)
        }
        36..=38 => linux_ofd_lock(fd, cmd, arg, true),
        F_SETFL => {
            if let Some(crate::fs::fd_table::FdKind::LinuxProc { file: mqueue::FD, pid, .. }) =
                crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind)
            {
                return mqueue::flags(pid, Some(arg));
            }
            if handlers::sys_fcntl(fd, cmd, arg as u32) == u32::MAX {
                return linux_err(EBADF);
            }
            event::set_nonblock(fd, arg & 0x800 != 0);
            if let Ok(id) = linux_file_global_id(fd) {
                crate::fs::vfs::set_fd_append(id, arg & 0o2000 != 0);
            }
            0
        }
        F_GETLK | F_SETLK | F_SETLKW => posix_lock(fd, cmd, arg, compat32()),
        #[cfg(target_arch = "x86_64")]
        12..=14 if compat32() => posix_lock(fd, cmd - 7, arg, false), // F_GETLK64
        _ => match handlers::sys_fcntl(fd, cmd, arg as u32) {
            u32::MAX => linux_err(EBADF),
            ret => anyos_u32_ret(ret),
        },
    }
}

fn linux_fd_is_socket(fd: u32) -> bool {
    crate::task::scheduler::current_fd_get(fd)
        .is_some_and(|e| matches!(e.kind, crate::fs::fd_table::FdKind::LinuxSocket { .. }))
}

pub(super) fn linux_ofd_lock(fd: u32, cmd: u32, arg: u64, check_pid: bool) -> u64 {
    record_lock(fd, cmd, arg, check_pid, false, (0, 0))
}

/// F_GETLK, F_SETLK and F_SETLKW: the lock belongs to the process.
fn posix_lock(fd: u32, cmd: u32, arg: u64, narrow: bool) -> u64 {
    use crate::{fs::fd_table::FdKind, task::scheduler};
    let Some(kind) = scheduler::current_fd_get(fd).map(|e| e.kind) else {
        return linux_err(EBADF);
    };
    let FdKind::File { global_id } = kind else {
        // Nobody else can lock a pipe, socket or terminal here.
        if cmd == 5 && !handlers::helpers::copy_to_user_bytes(arg, &2u16.to_ne_bytes(), 2) {
            return linux_err(EFAULT); // F_GETLK answers F_UNLCK
        }
        return 0;
    };
    let owner = (scheduler::current_lock_owner(true), scheduler::linux_process_id());
    let result = record_lock(fd, cmd + 31, arg, false, narrow, owner);
    // Another thread can close the descriptor while this one takes the lock.
    if result == 0 && scheduler::current_fd_get(fd).map(|e| e.kind) != Some(kind) {
        crate::fs::vfs::ofd::closing(global_id);
    }
    result
}

/// `narrow`: the first i386 `struct flock` with 32-bit offsets. `owner`:
/// descriptor table and process, or zero for the open file description.
fn record_lock(fd: u32, cmd: u32, arg: u64, check_pid: bool, narrow: bool, owner: (u64, u32)) -> u64 {
    use crate::fs::vfs::{self, ofd::{Lock, Op}};
    const F_OFD_GETLK: u32 = 36;
    const F_OFD_SETLKW: u32 = 38;
    const F_RDLCK: u16 = 0;
    const F_WRLCK: u16 = 1;
    const F_UNLCK: u16 = 2;
    let Some(crate::fs::fd_table::FdKind::File { global_id }) =
        crate::task::scheduler::current_fd_get(fd).map(|e| e.kind)
    else {
        return linux_err(EBADF);
    };
    // i386 fcntl64 uses 4-byte alignment for both 64-bit offsets.
    let (offset, bytes) = if narrow { (4, 16) } else if compat32() { (4, 24) } else { (8, 32) };
    let width = if narrow { 4 } else { 8 };
    if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, bytes)
        || (cmd == F_OFD_GETLK && !handlers::helpers::is_user_range_writable(arg, bytes))
    {
        return linux_err(EFAULT);
    }
    let (kind, whence, delta, len, pid) = unsafe {
        (
            (arg as *const u16).read_unaligned(),
            ((arg + 2) as *const u16).read_unaligned(),
            if narrow { ((arg + 4) as *const i32).read_unaligned() as i64 } else { read_u64(arg, offset) as i64 },
            if narrow { ((arg + 8) as *const i32).read_unaligned() as i64 } else { read_u64(arg, offset + 8) as i64 },
            ((arg + offset + 2 * width) as *const i32).read_unaligned(),
        )
    };
    if (check_pid && pid != 0) || !matches!(kind, F_RDLCK | F_WRLCK | F_UNLCK) {
        return linux_err(EINVAL);
    }
    let op = match (cmd, kind) {
        (F_OFD_GETLK, F_UNLCK) => return linux_err(EINVAL),
        (F_OFD_GETLK, _) => Op::Query,
        (_, F_UNLCK) => Op::Unlock,
        _ => Op::Set,
    };
    let (_, size, position, _, _) = match vfs::fstat_with_metadata(global_id) {
        Ok(stat) => stat,
        Err(_) => return linux_err(EBADF),
    };
    let base = match whence {
        0 => 0,
        1 => position,
        2 => size,
        _ => return linux_err(EINVAL),
    };
    let start = base as i128 + delta as i128;
    let (start, end) = match len.cmp(&0) {
        core::cmp::Ordering::Less => (start + len as i128, start),
        core::cmp::Ordering::Equal => (start, vfs::ofd::EOF as i128),
        core::cmp::Ordering::Greater => (start, start + len as i128),
    };
    if start < 0 {
        return linux_err(EINVAL);
    }
    if start >= vfs::ofd::EOF as i128 || end > vfs::ofd::EOF as i128 {
        return linux_err(75); // EOVERFLOW
    }
    let request = Lock { start: start as u64, end: end as u64, exclusive: kind == F_WRLCK, owner: owner.0, pid: owner.1 };
    let mut cookie = 0;
    loop {
        let conflict = match vfs::ofd::attempt(global_id, op, request, &mut cookie) {
            Ok(result) => result,
            Err(vfs::FsError::NoSpace) => return linux_err(37), // ENOLCK
            Err(e) => return linux_fs_err(e),
        };
        if op == Op::Query {
            unsafe {
                if let Some(lock) = conflict {
                    write_u16(arg, 0, if lock.exclusive { F_WRLCK } else { F_RDLCK });
                    write_u16(arg, 2, 0); // SEEK_SET
                    let len = if lock.end == vfs::ofd::EOF { 0 } else { lock.end - lock.start };
                    if narrow {
                        if lock.start > i32::MAX as u64 || len > i32::MAX as u64 {
                            return linux_err(75); // EOVERFLOW
                        }
                        write_u32(arg, 4, lock.start as u32);
                        write_u32(arg, 8, len as u32);
                    } else {
                        write_u64(arg, offset, lock.start);
                        write_u64(arg, offset + 8, len);
                    }
                    // OFD locks have no owner PID.
                    let pid = if lock.owner == 0 { u32::MAX } else { crate::task::scheduler::linux_pid_visible(lock.pid) };
                    write_u32(arg, offset + 2 * width, pid);
                } else {
                    write_u16(arg, 0, F_UNLCK);
                }
            }
            return 0;
        }
        if conflict.is_none() {
            return 0;
        }
        if cmd != F_OFD_SETLKW {
            return linux_err(EAGAIN);
        }
        if crate::task::scheduler::current_signal_interrupts_io() {
            return linux_err(ERESTARTSYS);
        }
        handlers::sys_sleep(2);
    }
}

fn linux_fcntl_getfl(fd: u32) -> u64 {
    const O_WRONLY: u64 = 0o1;
    const O_RDWR: u64 = 0o2;
    const O_APPEND: u64 = 0o2000;
    const O_NONBLOCK: u64 = 0o4000;

    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };

    let mut flags = if entry.flags.nonblock { O_NONBLOCK } else { 0 };
    flags |= match entry.kind {
        crate::fs::fd_table::FdKind::LinuxProc { file: mqueue::FD, pid, .. } => return mqueue::flags(pid, None),
        crate::fs::fd_table::FdKind::UnixPty { end } => end.access as u64,
        crate::fs::fd_table::FdKind::LinuxPath { id } => return opath::flags(id),
        crate::fs::fd_table::FdKind::File { global_id } => {
            match crate::fs::vfs::get_fd_flags(global_id) {
                Ok(file_flags) => {
                    let access = match (file_flags.read, file_flags.write) {
                        (true, true) => O_RDWR,
                        (false, true) => O_WRONLY,
                        _ => 0,
                    };
                    access | if file_flags.append { O_APPEND } else { 0 }
                }
                Err(_) => return linux_err(EBADF),
            }
        }
        crate::fs::fd_table::FdKind::LinuxEvent { id } => {
            if let Some(status) = event::status(id) { return status; }
            O_RDWR
        }
        crate::fs::fd_table::FdKind::PipeRead { .. }
        | crate::fs::fd_table::FdKind::LinuxProc { .. } => 0,
        crate::fs::fd_table::FdKind::PipeWrite { pipe_id } => {
            O_WRONLY | if crate::ipc::anon_pipe::packet_mode(pipe_id) { packet_pipe::DIRECT } else { 0 }
        }
        crate::fs::fd_table::FdKind::PipeReadWrite { .. } => O_RDWR,
        crate::fs::fd_table::FdKind::Tty
        | crate::fs::fd_table::FdKind::PtySlave { .. }
        | crate::fs::fd_table::FdKind::LinuxSocket { .. }
        | crate::fs::fd_table::FdKind::LinuxFramebuffer { .. } => O_RDWR,
        crate::fs::fd_table::FdKind::None => return linux_err(EBADF),
    };

    flags
}

pub(super) fn linux_flock(fd: u32, operation: u64) -> u64 {
    const LOCK_SH: u64 = 1;
    const LOCK_EX: u64 = 2;
    const LOCK_NB: u64 = 4;
    const LOCK_UN: u64 = 8;

    let exclusive = match operation & !LOCK_NB {
        LOCK_SH => Some(false),
        LOCK_EX => Some(true),
        LOCK_UN => None,
        _ => return linux_err(EINVAL),
    };
    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    let crate::fs::fd_table::FdKind::File { global_id } = entry.kind else {
        return linux_err(EINVAL);
    };
    let mut cookie = 0;
    loop {
        match crate::fs::vfs::try_file_lock(global_id, exclusive, &mut cookie) {
            Ok(true) => return 0,
            Err(_) => return linux_err(EBADF),
            Ok(false) if operation & LOCK_NB != 0 => return linux_err(EAGAIN),
            Ok(false) => {}
        }
        if crate::task::scheduler::current_has_pending_signal() {
            return linux_err(ERESTARTSYS);
        }
        handlers::sys_sleep(2);
    }
}

/// The native calls refuse more at once. Linux also has a limit and transfers
/// a part then. Programs go on with the rest.
const TRANSFER_LIMIT: u64 = 0x1000_0000;

pub(super) fn linux_read(fd: u32, buf_ptr: u64, len: u64) -> u64 {
    if len > u32::MAX as u64 {
        return linux_err(EINVAL);
    }
    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    match entry.kind {
        crate::fs::fd_table::FdKind::UnixPty { end } => {
            return ptmx::transfer(end, buf_ptr, len, entry.flags.nonblock, false);
        }
        crate::fs::fd_table::FdKind::LinuxPath { .. } => return linux_err(EBADF),
        crate::fs::fd_table::FdKind::PipeRead { pipe_id }
        | crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id } => {
            return socket::pair_read(pipe_id, buf_ptr, len, entry.flags.nonblock);
        }
        crate::fs::fd_table::FdKind::LinuxProc {
            file,
            pid,
            position,
            ..
        } => {
            #[cfg(target_arch = "x86_64")]
            if let Some(result) = module_dev::read(fd, buf_ptr, len) { return result; }
            return linux_read_proc_file(fd, file, pid, position, buf_ptr, len as u32);
        }
        crate::fs::fd_table::FdKind::LinuxEvent { id } => {
            return event::counter_io(id, buf_ptr, len, entry.flags.nonblock, false);
        }
        crate::fs::fd_table::FdKind::LinuxSocket { .. } => {
            return socket_read(fd, buf_ptr, len);
        }
        crate::fs::fd_table::FdKind::LinuxFramebuffer { position } => {
            return linux_fb_read(fd, position, buf_ptr, len);
        }
        _ => {}
    }
    let len = len.min(TRANSFER_LIMIT);
    let ret = transfer_ret(handlers::read_from_entry(fd, buf_ptr, len as u32, Some(entry)), buf_ptr, len, true);
    if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
        trace::trace_file_io("file-read", fd, global_id, len, ret, buf_ptr);
    }
    ret
}

/// The native calls have one value for every failure without a reason of the
/// file system. Tell memory apart that is not there, or that a `read` into it
/// may not change.
fn transfer_ret(ret: u32, buf_ptr: u64, len: u64, read: bool) -> u64 {
    use handlers::helpers::{is_user_range_accessible, is_user_range_writable};
    if ret == u32::MAX && !(if read { is_user_range_writable(buf_ptr, len) } else { is_user_range_accessible(buf_ptr, len) }) {
        return linux_err(EFAULT);
    }
    anyos_u32_ret(ret)
}

pub(super) fn linux_write(fd: u32, buf_ptr: u64, len: u64) -> u64 {
    if len > u32::MAX as u64 {
        return linux_err(EINVAL);
    }
    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    if let crate::fs::fd_table::FdKind::UnixPty { end } = entry.kind {
        return ptmx::transfer(end, buf_ptr, len, entry.flags.nonblock, true);
    }
    if let crate::fs::fd_table::FdKind::LinuxPath { .. } = entry.kind { return linux_err(EBADF); }
    if let crate::fs::fd_table::FdKind::LinuxProc { file, pid, .. } = entry.kind {
        if let Some(result) = module_dev::write(fd, buf_ptr, len) { return result; }
        if file & PROC_WRITABLE == 0 { return linux_err(EBADF); }
        let file = file & !(PROC_WRITABLE | PROC_WRITEONLY);
        if file == procfs::PING_RANGE { return procfs::write_ping(pid, buf_ptr, len); }
        if file == LINUX_PROC_PID_COMM { return procfs::write_comm(pid, buf_ptr, len); }
        if file == procfs::OOM_ADJ { return procfs::write_oom(pid, buf_ptr, len); }
        if file == IP_FORWARD { return procfs::write_forwarding(buf_ptr, len); }
        if file == LINUX_DEV_URANDOM { return procfs::write_memory_device(pid, buf_ptr, len); }
        if devices::mounted(file) { return devices::write(file, pid, buf_ptr, len); }
        return namespace::write_map(file, pid, buf_ptr, len);
    }
    if let crate::fs::fd_table::FdKind::PipeWrite { pipe_id } | crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id } = entry.kind {
        if len > crate::ipc::anon_pipe::PIPE_BUF_SIZE as u64 {
            let limit = crate::ipc::anon_pipe::LINUX_CAPACITY as u64;
            if crate::ipc::anon_pipe::packet_mode(pipe_id) {
                return packet_pipe::transfer(pipe_id, &[(buf_ptr, len)], true, entry.flags.nonblock);
            }
            // PIPE_BUF is an atomicity guarantee. A blocking stream write
            // continues as readers drain the pipe. Keep the kernel copy
            // bounded and preserve progress on interruption or peer close.
            let mut done = 0;
            while done < len {
                let n = (len - done).min(limit);
                let Some(ptr) = buf_ptr.checked_add(done) else {
                    return if done == 0 { linux_err(EFAULT) } else { done };
                };
                let ret = socket::pair_write(pipe_id, false, ptr, n, entry.flags.nonblock);
                if (ret as i64) < 0 {
                    return if done == 0 { ret } else { done };
                }
                done += ret;
                if ret < n || entry.flags.nonblock {
                    break;
                }
            }
            return done;
        }
        return socket::pair_write(pipe_id, false, buf_ptr, len, entry.flags.nonblock);
    }
    if let crate::fs::fd_table::FdKind::LinuxSocket { .. } = entry.kind {
        return socket_write(fd, buf_ptr, len);
    }
    if let crate::fs::fd_table::FdKind::LinuxEvent { id } = entry.kind {
        return event::counter_io(id, buf_ptr, len, entry.flags.nonblock, true);
    }
    if let crate::fs::fd_table::FdKind::LinuxFramebuffer { position } = entry.kind {
        return linux_fb_write(fd, position, buf_ptr, len);
    }
    let len = len.min(TRANSFER_LIMIT);
    let ret = transfer_ret(handlers::sys_write(fd, buf_ptr, len as u32), buf_ptr, len, false);
    if entry.kind == crate::fs::fd_table::FdKind::Tty && ret == linux_err(EPERM) {
        return linux_err(EPIPE);
    }
    if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
        if ret == linux_err(EACCES) {
            return linux_err(write_errno(global_id, crate::fs::vfs::FsError::PermissionDenied));
        }
        inotify::modified(global_id, ret);
        trace::trace_file_io("file-write", fd, global_id, len, ret, buf_ptr);
    }
    ret
}

pub(super) fn linux_pipe2(pipefd_ptr: u64, linux_flags: u64) -> u64 {
    use crate::{fs::fd_table::{FdFlags, FdKind}, ipc::anon_pipe, task::scheduler};
    const O_NONBLOCK: u64 = 0x800;
    const O_CLOEXEC: u64 = 0x80000;
    const SUPPORTED: u64 = O_NONBLOCK | O_CLOEXEC | packet_pipe::DIRECT;
    let linux_flags = linux_flags as u32 as u64;

    if (linux_flags & !SUPPORTED) != 0 {
        return linux_err(EINVAL);
    }
    if !handlers::helpers::is_user_range_writable(pipefd_ptr, 8) {
        return linux_err(EFAULT);
    }
    let Some(info) = fifo::anonymous_info() else { return linux_err(28); };
    let pipe_id = anon_pipe::create_linux_pipe(linux_flags & packet_pipe::DIRECT != 0, info);
    if pipe_id == 0 {
        return linux_err(23); // ENFILE
    }
    let flags = FdFlags {
        cloexec: linux_flags & O_CLOEXEC != 0,
        nonblock: linux_flags & O_NONBLOCK != 0,
    };
    let kinds = [FdKind::PipeRead { pipe_id }, FdKind::PipeWrite { pipe_id }];
    let Some([rx, tx]) = scheduler::current_fd_alloc_pair(kinds, flags) else {
        anon_pipe::decref_duplex(pipe_id);
        return linux_err(24); // EMFILE
    };
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&rx.to_ne_bytes());
    out[4..].copy_from_slice(&tx.to_ne_bytes());
    if !handlers::helpers::copy_to_user_bytes(pipefd_ptr, &out, 8) {
        if scheduler::current_fd_close_if(rx, kinds[0]) { anon_pipe::decref_read(pipe_id); }
        if scheduler::current_fd_close_if(tx, kinds[1]) { anon_pipe::decref_write(pipe_id); }
        return linux_err(EFAULT);
    }

    0
}

pub(super) fn linux_lseek(fd: u32, offset: u64, whence: u64) -> u64 {
    // Positions cover the full u64 range — the final range check happens in
    // vfs::lseek after whence is applied.
    let signed_offset = offset as i64;
    let whence = match whence {
        0 | 1 | 2 => whence as u32,
        _ => return linux_err(EINVAL),
    };

    if let Some(entry) = crate::task::scheduler::current_fd_get(fd) {
        match entry.kind {
            crate::fs::fd_table::FdKind::File { global_id } => {
                return match crate::fs::vfs::lseek(global_id, signed_offset, whence) {
                    Ok(pos) => pos as u64,
                    Err(e) => linux_err(fs_errno(e)),
                };
            }
            crate::fs::fd_table::FdKind::LinuxProc {
                file,
                pid,
                position,
                ..
            } => {
                #[cfg(target_arch = "x86_64")]
                if let Some(result) = module_dev::seek(fd, signed_offset, whence as u64) { return result; }
                let size = linux_proc_content_len(file, pid) as i64;
                let base = match whence {
                    0 => 0,
                    1 => position as i64,
                    2 => size,
                    _ => unreachable!(),
                };
                let next = base.saturating_add(signed_offset);
                if next < 0 || next > u32::MAX as i64 {
                    return linux_err(EINVAL);
                }
                if !crate::task::scheduler::current_fd_set_linux_proc_position(fd, next as u32) {
                    return linux_err(EBADF);
                }
                return next as u64;
            }
            crate::fs::fd_table::FdKind::LinuxFramebuffer { position } => {
                return linux_fb_lseek(fd, position, signed_offset, whence);
            }
            crate::fs::fd_table::FdKind::PipeRead { .. }
            | crate::fs::fd_table::FdKind::PipeWrite { .. }
            | crate::fs::fd_table::FdKind::PipeReadWrite { .. }
            | crate::fs::fd_table::FdKind::Tty
            | crate::fs::fd_table::FdKind::UnixPty { .. }
            | crate::fs::fd_table::FdKind::PtySlave { .. }
            | crate::fs::fd_table::FdKind::LinuxEvent { .. }
            | crate::fs::fd_table::FdKind::LinuxSocket { .. } => return linux_err(ESPIPE),
            crate::fs::fd_table::FdKind::LinuxPath { .. } | crate::fs::fd_table::FdKind::None => return linux_err(EBADF),
        }
    } else {
        return linux_err(EBADF);
    }
}

pub(super) fn linux_pread64(fd: u32, buf_ptr: u64, len: u64, offset: u64) -> u64 {
    if buf_ptr == 0 || len > usize::MAX as u64 {
        return linux_err(EFAULT);
    }
    use crate::fs::fd_table::FdKind;
    let global_id = match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
        Some(FdKind::LinuxProc { file, pid, .. }) => {
            if offset > u32::MAX as u64 || len > u32::MAX as u64 {
                return linux_err(EINVAL);
            }
            if file & !PROC_WRITABLE == LINUX_DEV_URANDOM { return procfs::read_memory_device(pid, buf_ptr, len); }
            return linux_copy_proc_content(file, pid, offset as u32, buf_ptr, len as u32);
        }
        Some(FdKind::LinuxFramebuffer { .. }) => return linux_fb_pread(buf_ptr, len, offset),
        Some(FdKind::File { global_id }) => global_id,
        _ => return linux_err(EBADF),
    };
    match linux_pread_file(global_id, buf_ptr, len as usize, offset) {
        Ok(n) => n as u64,
        Err(errno) => linux_err(errno),
    }
}

pub(super) fn linux_pwrite64(fd: u32, buf_ptr: u64, len: u64, offset: u64) -> u64 {
    if len == 0 {
        return 0;
    }
    if buf_ptr == 0 || len > u32::MAX as u64 {
        return linux_err(EFAULT);
    }
    if let Some(entry) = crate::task::scheduler::current_fd_get(fd) {
        if let crate::fs::fd_table::FdKind::LinuxFramebuffer { .. } = entry.kind {
            return linux_fb_pwrite(buf_ptr, len, offset);
        }
    }
    match linux_write_fd_at(fd, buf_ptr, len as usize, offset) {
        Ok(n) => {
            if inotify::active() && n != 0 {
                if let Ok(path) = linux_fd_path(fd) {
                    inotify::notify(&path, inotify::MODIFY);
                }
            }
            n as u64
        }
        Err(errno) => linux_err(errno),
    }
}

/// Write data that the kernel read for sendfile.
fn write_payload(fd: u32, data: &[u8]) -> Result<usize, i32> {
    use crate::fs::fd_table::FdKind;
    let entry = crate::task::scheduler::current_fd_get(fd).ok_or(EBADF)?;
    let payload = socket::Payload::Kernel(data);
    let sent = match entry.kind {
        FdKind::File { .. } => return linux_write_fd_kernel(fd, data, None),
        FdKind::LinuxSocket { .. } => socket::socket_write_data(fd, payload, data.len() as u64, 0),
        FdKind::PipeWrite { pipe_id } | FdKind::PipeReadWrite { pipe_id }
            if !crate::ipc::anon_pipe::packet_mode(pipe_id) =>
        {
            socket::pair_send_data(pipe_id, false, payload, data.len() as u64, entry.flags.nonblock, 0)
        }
        FdKind::PipeRead { .. } => return Err(EBADF),
        _ => return Err(EINVAL),
    };
    if (sent as i64) < 0 { Err((sent as i64).unsigned_abs() as i32) } else { Ok(sent as usize) }
}

pub(super) fn linux_sendfile(out_fd: u32, in_fd: u32, offset_ptr: u64, count: u64) -> u64 {
    use crate::fs::{fd_table::FdKind, vfs};
    let get = crate::task::scheduler::current_fd_get;
    let (Some(source), Some(_)) = (get(in_fd), get(out_fd)) else {
        return linux_err(EBADF);
    };
    // Programs copy by hand when the source cannot be read at a position.
    let FdKind::File { global_id } = source.kind else {
        return linux_err(EINVAL);
    };
    if offset_ptr != 0 && !handlers::helpers::is_user_range_writable(offset_ptr, 8) {
        return linux_err(EFAULT);
    }
    let start = if offset_ptr != 0 {
        let raw = unsafe { read_u64(offset_ptr, 0) };
        if raw > i64::MAX as u64 {
            return linux_err(EINVAL);
        }
        raw
    } else {
        match vfs::lseek(global_id, 0, 1) {
            Ok(position) => position as u64,
            Err(e) => return linux_fs_err(e),
        }
    };

    let limit = count.min(TRANSFER_LIMIT);
    let mut buf = alloc::vec![0u8; limit.min(4 * LINUX_COPY_CHUNK as u64) as usize];
    let mut total = 0u64;
    let mut failed = None;
    'copy: while total < limit {
        let want = (buf.len() as u64).min(limit - total) as usize;
        let nread = match linux_read_fd_kernel(in_fd, &mut buf[..want], Some(start + total)) {
            Ok(0) => break,
            Ok(n) => n,
            Err(errno) => {
                failed = Some(errno);
                break;
            }
        };
        let mut done = 0;
        while done < nread {
            match write_payload(out_fd, &buf[done..nread]) {
                Ok(0) => break 'copy,
                Ok(n) => {
                    done += n;
                    total += n as u64;
                }
                Err(errno) => {
                    failed = Some(errno);
                    break 'copy;
                }
            }
        }
    }

    // Only what the receiver took counts, for the position as well.
    if offset_ptr != 0 {
        if !handlers::helpers::copy_to_user_bytes(offset_ptr, &(start + total).to_ne_bytes(), 8) {
            return linux_err(EFAULT);
        }
    } else if total != 0 {
        let _ = vfs::lseek(global_id, (start + total) as i64, 0);
    }
    match failed {
        Some(errno) if total == 0 => linux_err(errno),
        _ => total,
    }
}

pub(super) fn linux_copy_file_range(
    fd_in: u32,
    off_in_ptr: u64,
    fd_out: u32,
    off_out_ptr: u64,
    len: u64,
    flags: u64,
) -> u64 {
    if flags != 0 {
        return linux_err(EINVAL);
    }
    if len == 0 {
        return 0;
    }
    if off_in_ptr != 0 && !handlers::helpers::is_user_range_accessible(off_in_ptr, 8) {
        return linux_err(EFAULT);
    }
    if off_out_ptr != 0 && !handlers::helpers::is_user_range_accessible(off_out_ptr, 8) {
        return linux_err(EFAULT);
    }

    let mut off_in = if off_in_ptr != 0 {
        Some(unsafe { read_u64(off_in_ptr, 0) })
    } else {
        None
    };
    let mut off_out = if off_out_ptr != 0 {
        Some(unsafe { read_u64(off_out_ptr, 0) })
    } else {
        None
    };

    let mut total = 0usize;
    let limit = len.min(u32::MAX as u64) as usize;
    let mut buf = [0u8; LINUX_COPY_CHUNK];
    while total < limit {
        let want = core::cmp::min(buf.len(), limit - total);
        let nread = match linux_read_fd_kernel(fd_in, &mut buf[..want], off_in) {
            Ok(0) => break,
            Ok(n) => n,
            Err(errno) => {
                return if total > 0 {
                    total as u64
                } else {
                    linux_err(errno)
                };
            }
        };
        let nwritten = match linux_write_fd_kernel(fd_out, &buf[..nread], off_out) {
            Ok(n) => n,
            Err(errno) => {
                return if total > 0 {
                    total as u64
                } else {
                    linux_err(errno)
                };
            }
        };
        if let Some(off) = off_in {
            off_in = Some(off.saturating_add(nwritten as u64));
        }
        if let Some(off) = off_out {
            off_out = Some(off.saturating_add(nwritten as u64));
        }
        total += nwritten;
        if nwritten < nread {
            break;
        }
    }

    if let Some(off) = off_in {
        unsafe {
            write_u64(off_in_ptr, 0, off);
        }
    }
    if let Some(off) = off_out {
        unsafe {
            write_u64(off_out_ptr, 0, off);
        }
    }
    total as u64
}

fn linux_file_global_id(fd: u32) -> Result<u32, i32> {
    let entry = crate::task::scheduler::current_fd_get(fd).ok_or(EBADF)?;
    match entry.kind {
        crate::fs::fd_table::FdKind::File { global_id } => Ok(global_id),
        _ => Err(EBADF),
    }
}

fn linux_read_fd_kernel(fd: u32, buf: &mut [u8], offset: Option<u64>) -> Result<usize, i32> {
    let global_id = linux_file_global_id(fd)?;
    if let Some(offset) = offset {
        if offset > i64::MAX as u64 {
            return Err(EINVAL);
        }
        // Position-independent read: read_at does not disturb the file's
        // stored position, so no fstat (a full directory walk) or lseek
        // save/restore is needed. Fall back to the seek dance only if the
        // backend cannot do positional reads.
        match crate::fs::vfs::read_at(global_id, offset, buf) {
            Ok(n) => Ok(n),
            Err(crate::fs::vfs::FsError::NotSupported) => {
                let old_pos = crate::fs::vfs::lseek(global_id, 0, 1).map_err(fs_errno)?;
                crate::fs::vfs::lseek(global_id, offset as i64, 0).map_err(fs_errno)?;
                let result = crate::fs::vfs::read(global_id, buf).map_err(fs_errno);
                let _ = crate::fs::vfs::lseek(global_id, old_pos as i64, 0);
                result
            }
            Err(e) => Err(fs_errno(e)),
        }
    } else {
        crate::fs::vfs::read(global_id, buf).map_err(fs_errno)
    }
}

/// Linux reports a descriptor that is not open for writing as a bad one, while
/// the VFS denies the access, as Windows programs expect it.
fn write_errno(global_id: u32, error: crate::fs::vfs::FsError) -> i32 {
    use crate::fs::vfs::{get_fd_flags, FsError};
    if matches!(error, FsError::PermissionDenied) && get_fd_flags(global_id).is_ok_and(|flags| !flags.write) {
        return EBADF;
    }
    fs_errno(error)
}

fn linux_write_fd_kernel(fd: u32, buf: &[u8], offset: Option<u64>) -> Result<usize, i32> {
    let global_id = linux_file_global_id(fd)?;
    if let Some(offset) = offset {
        if offset > i64::MAX as u64 {
            return Err(EINVAL);
        }
        crate::fs::vfs::write_at(global_id, offset, buf).map_err(|e| write_errno(global_id, e))
    } else {
        crate::fs::vfs::write(global_id, buf).map_err(|e| write_errno(global_id, e))
    }
}

fn linux_write_fd_at(fd: u32, buf_ptr: u64, len: usize, offset: u64) -> Result<usize, i32> {
    // off_t is signed; positions beyond i64::MAX are invalid.
    if offset > i64::MAX as u64 {
        return Err(EINVAL);
    }
    let global_id = linux_file_global_id(fd)?;
    #[cfg(target_arch = "x86_64")]
    let mapping = if crate::fs::vfs::shm::get(global_id).is_none() && crate::memory::vma::shared_files::any() {
        crate::fs::vfs::file_mapping_cookie(global_id)
            .zip(crate::task::scheduler::current_thread_page_directory())
    } else {
        None
    };
    let mut total = 0usize;
    let mut result = Ok(0usize);
    while total < len {
        let chunk_len = core::cmp::min(LINUX_COPY_CHUNK, len - total);
        let Some(buf) = handlers::helpers::copy_user_bytes(
            buf_ptr.wrapping_add(total as u64),
            chunk_len,
            LINUX_COPY_CHUNK,
        ) else {
            result = if total > 0 { Ok(total) } else { Err(EFAULT) };
            break;
        };
        let written = crate::fs::vfs::write_at(global_id, offset + total as u64, &buf);
        match written.map_err(|e| write_errno(global_id, e)) {
            Ok(0) => {
                result = Ok(total);
                break;
            }
            Ok(n) => {
                #[cfg(target_arch = "x86_64")]
                if let Some((cookie, pd)) = mapping {
                    crate::memory::vma::shared_files::mirror_write(
                        pd, cookie, offset + total as u64, &buf[..n],
                    );
                }
                total += n;
                if n < chunk_len {
                    result = Ok(total);
                    break;
                }
                result = Ok(total);
            }
            Err(errno) => {
                result = if total > 0 { Ok(total) } else { Err(errno) };
                break;
            }
        }
    }

    result
}

pub(super) fn linux_readv(fd: u32, iov_ptr: u64, iovcnt: u64) -> u64 {
    linux_iov_io(fd, iov_ptr, iovcnt, false)
}

pub(super) fn linux_writev(fd: u32, iov_ptr: u64, iovcnt: u64) -> u64 {
    linux_iov_io(fd, iov_ptr, iovcnt, true)
}

/// preadv, preadv2, pwritev and pwritev2. The kernel gets the offset in two
/// halves for the sake of 32-bit systems, here the first holds all of it.
pub(super) fn linux_iov_at(fd: u32, iov_ptr: u64, iovcnt: u64, offset: u64, flags: u64, write: bool) -> u64 {
    const HIPRI_DSYNC_SYNC: u64 = 7;
    if flags & !HIPRI_DSYNC_SYNC != 0 {
        return linux_err(EOPNOTSUPP);
    }
    if iovcnt > 1024 || offset > i64::MAX as u64 {
        return linux_err(EINVAL);
    }
    if iovcnt != 0 && !handlers::helpers::is_user_range_accessible(iov_ptr, iovcnt * 16) {
        return linux_err(EFAULT);
    }
    let mut total = 0u64;
    for i in 0..iovcnt {
        let (base, len) = unsafe { (read_u64(iov_ptr, i * 16), read_u64(iov_ptr, i * 16 + 8)) };
        if len == 0 {
            continue;
        }
        let at = offset.saturating_add(total);
        let done = if write { linux_pwrite64(fd, base, len, at) } else { linux_pread64(fd, base, len, at) };
        if (done as i64) < 0 {
            return if total == 0 { done } else { total };
        }
        total += done;
        if done != len {
            break;
        }
    }
    if write && flags != 0 && total != 0 {
        let synced = fs::linux_fsync(fd);
        if (synced as i64) < 0 {
            return synced;
        }
    }
    total
}

pub(super) fn linux_iov_io(fd: u32, iov_ptr: u64, iovcnt: u64, write: bool) -> u64 {
    const IOV_MAX: u64 = 1024;
    if iov_ptr == 0 || iovcnt > IOV_MAX {
        return linux_err(EINVAL);
    }
    let compat = compat32();
    let Some(iov_bytes) = iovcnt.checked_mul(if compat { 8 } else { 16 }) else {
        return linux_err(EINVAL);
    };
    if !handlers::helpers::is_user_range_accessible(iov_ptr, iov_bytes) {
        return linux_err(EFAULT);
    }
    if let Some(result) = packet_pipe::vectored(fd, iov_ptr, iovcnt, write, compat) {
        return result;
    }
    if write && !compat {
        if let Some(entry) = crate::task::scheduler::current_fd_get(fd) {
            if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
                let ret = linux_writev_file(global_id, iov_ptr, iovcnt);
                inotify::modified(global_id, ret);
                return ret;
            }
        }
    }
    let mut total = 0u64;
    for i in 0..iovcnt {
        let (base, len) = if compat {
            let pair = unsafe { read_u64(iov_ptr, i * 8) };
            (pair as u32 as u64, pair >> 32)
        } else {
            unsafe { (read_u64(iov_ptr, i * 16), read_u64(iov_ptr, i * 16 + 8)) }
        };
        if len == 0 {
            continue;
        }
        if len > u32::MAX as u64 {
            return linux_err(EINVAL);
        }
        let ret = if write {
            let ret = linux_write(fd, base, len);
            if (ret as i64) < 0 {
                ret as u32
            } else {
                ret as u32
            }
        } else {
            let ret = linux_read(fd, base, len);
            if (ret as i64) < 0 {
                ret as u32
            } else {
                ret as u32
            }
        };
        if (ret as i32) < 0 {
            return if total == 0 {
                anyos_u32_ret(ret)
            } else {
                total
            };
        }
        total += ret as u64;
        if ret as u64 != len {
            break;
        }
    }
    total
}

fn linux_writev_file(global_id: u32, iov_ptr: u64, iovcnt: u64) -> u64 {
    let coalesce_cap = crate::fs::vfs::preferred_write_chunk(global_id)
        .min(LINUX_WRITEV_COALESCE_MAX)
        .max(LINUX_COPY_CHUNK);
    let mut pending = Vec::with_capacity(coalesce_cap);
    let mut total = 0u64;

    for i in 0..iovcnt {
        let base = unsafe { read_u64(iov_ptr, i * 16) };
        let len = unsafe { read_u64(iov_ptr, i * 16 + 8) };
        if len == 0 {
            continue;
        }
        if len > u32::MAX as u64 {
            return linux_err(EINVAL);
        }

        let mut copied = 0usize;
        let len_usize = len as usize;
        while copied < len_usize {
            if pending.len() == coalesce_cap {
                match linux_writev_flush_pending(global_id, &mut pending, &mut total) {
                    Ok(true) => {}
                    Ok(false) => return total,
                    Err(errno) => return if total == 0 { linux_err(errno) } else { total },
                }
            }

            let room = coalesce_cap - pending.len();
            let take = (len_usize - copied).min(room);
            let Some(ptr) = base.checked_add(copied as u64) else {
                match linux_writev_flush_pending(global_id, &mut pending, &mut total) {
                    Ok(true) | Ok(false) => {}
                    Err(errno) => return if total == 0 { linux_err(errno) } else { total },
                }
                return if total == 0 { linux_err(EFAULT) } else { total };
            };

            if !linux_append_user_bytes(&mut pending, ptr, take) {
                match linux_writev_flush_pending(global_id, &mut pending, &mut total) {
                    Ok(true) | Ok(false) => {}
                    Err(errno) => return if total == 0 { linux_err(errno) } else { total },
                }
                return if total == 0 { linux_err(EFAULT) } else { total };
            }
            copied += take;
        }
    }

    match linux_writev_flush_pending(global_id, &mut pending, &mut total) {
        Ok(_) => total,
        Err(errno) => {
            if total == 0 {
                linux_err(errno)
            } else {
                total
            }
        }
    }
}

fn linux_append_user_bytes(out: &mut Vec<u8>, ptr: u64, len: usize) -> bool {
    if len == 0 {
        return true;
    }
    handlers::helpers::append_user_bytes(out, ptr, len)
}

fn linux_writev_flush_pending(
    global_id: u32,
    pending: &mut Vec<u8>,
    total: &mut u64,
) -> Result<bool, i32> {
    if pending.is_empty() {
        return Ok(true);
    }
    let requested = pending.len();
    match crate::fs::vfs::write(global_id, pending.as_slice()).map_err(|e| write_errno(global_id, e)) {
        Ok(n) => {
            *total += n as u64;
            pending.clear();
            Ok(n == requested)
        }
        Err(errno) => Err(errno),
    }
}

pub(super) fn linux_select(
    nfds: u64,
    readfds: u64,
    writefds: u64,
    exceptfds: u64,
    timeout: u64,
) -> u64 {
    select_wait(nfds, readfds, writefds, exceptfds, select_timeval_ticks(timeout))
}

pub(super) fn linux_pselect6(
    nfds: u64,
    readfds: u64,
    writefds: u64,
    exceptfds: u64,
    timeout: u64,
    sigmask_data: u64,
    time32: bool,
) -> u64 {
    // pselect6_time64 changes only the timespec. Pointers, size_t and
    // fd_set words still have the width of the calling process.
    let compat = compat32();
    let (mask, size) = if sigmask_data == 0 {
        (0, 0)
    } else {
        let bytes = if compat { 8 } else { 16 };
        if (compat && sigmask_data > (1u64 << 32) - bytes)
            || !handlers::helpers::is_user_range_accessible(sigmask_data, bytes)
        {
            return linux_err(EFAULT);
        }
        let first = unsafe { read_u64(sigmask_data, 0) };
        if compat {
            (first as u32 as u64, first >> 32)
        } else {
            (first, unsafe { read_u64(sigmask_data, 8) })
        }
    };
    masked_timespec_wait(timeout, time32, mask, size, |limit| {
        select_wait(nfds, readfds, writefds, exceptfds, Ok(limit))
    })
}

// Raw pselect6 and ppoll share timeout semantics, including the remaining
// time on interruption. Only the time fields change for i386 time64.
fn masked_timespec_wait(
    timeout: u64,
    time32: bool,
    mask: u64,
    size: u64,
    wait: impl FnOnce(Option<u32>) -> u64,
) -> u64 {
    let duration = if timeout == 0 {
        None
    } else {
        match read_timespec(timeout, time32) {
            Ok([s, ns]) => Some(s as u128 * 1_000_000_000 + ns as u128),
            Err(errno) => return linux_err(errno),
        }
    };
    let limit = duration.map(|ns| ms_to_ticks(ns.div_ceil(1_000_000).min(u64::MAX as u128) as u64));
    let start = linux_monotonic_ns();
    let result = masked_wait(mask, size, || wait(limit));

    // The libc wrappers supply a private copy. A read-only timeout is
    // legal too. Avoid a page-table walk for zero-time readiness probes.
    if let Some(ns) =
        duration.filter(|&ns| ns != 0 && ((result as i64) >= 0 || result == linux_err(EINTR)))
    {
        let elapsed = linux_monotonic_ns() - start;
        let left = if result == 0 { 0 } else {
            ns.saturating_sub(elapsed)
        };
        let sec = (left / 1_000_000_000) as u64;
        let nsec = (left % 1_000_000_000) as u64;
        if time32 {
            let pair = sec | nsec << 32;
            let _ = handlers::helpers::copy_to_user_bytes(timeout, &pair.to_le_bytes(), 8);
        } else {
            let pair = sec as u128 | (nsec as u128) << 64;
            let _ = handlers::helpers::copy_to_user_bytes(timeout, &pair.to_le_bytes(), 16);
        }
    }
    result
}

fn select_wait(
    nfds: u64,
    readfds: u64,
    writefds: u64,
    exceptfds: u64,
    timeout: Result<Option<u32>, i32>,
) -> u64 {
    // Programs may pass their limit. Numbers that nothing here has are left out.
    let Ok(nfds) = u32::try_from(nfds as i32) else {
        return linux_err(EINVAL);
    };
    let nfds = u64::from(nfds.min(crate::task::scheduler::current_fd_end().max(1024) as u32));
    let limit = match timeout {
        Ok(limit) => limit,
        Err(errno) => return linux_err(errno),
    };
    let word = if compat32() { 4 } else { 8 };
    let bytes = (nfds.div_ceil(word * 8) * word) as usize;
    let sets = [readfds, writefds, exceptfds];
    // Nearly all programs stay below 1024 descriptors.
    let mut small = [0u8; 6 * 128];
    let mut large = Vec::new();
    let size = bytes.max(128);
    let buffer = if size == 128 {
        &mut small[..]
    } else {
        if large.try_reserve_exact(6 * size).is_err() {
            return linux_err(ENOMEM);
        }
        large.resize(6 * size, 0);
        large.as_mut_slice()
    };
    let (input, output) = buffer.split_at_mut(3 * size);
    for (i, &ptr) in sets.iter().enumerate() {
        if ptr == 0 || bytes == 0 {
            continue;
        }
        if (word == 4 && ptr > (1u64 << 32) - bytes as u64)
            || !handlers::helpers::is_user_range_accessible(ptr, bytes as u64)
        {
            return linux_err(EFAULT);
        }
        unsafe { core::ptr::copy_nonoverlapping(ptr as *const u8, input[i * size..][..bytes].as_mut_ptr(), bytes) };
    }

    // Do not touch the user's sets on EINTR. CMake's SIGCHLD handler writes
    // to a self-pipe and retries pselect with exactly the same descriptors.
    // Publishing an empty set on the first poll loses the wakeup forever.
    let start = wait_start();
    let mut data = None;
    loop {
        crate::net::poll();
        output.fill(0);
        let mut ready = 0u64;
        for fd in 0..nfds {
            let byte = (fd / 8) as usize;
            let bit = 1u8 << (fd % 8);
            let mut requested = 0;
            for (i, mask) in [1, 4, 2].iter().enumerate() {
                if input[i * size + byte] & bit != 0 {
                    requested |= *mask;
                }
            }
            if requested == 0 {
                continue;
            }
            let revents = linux_fd_poll_revents_for_fd(fd as u32, requested);
            if revents & 0x20 != 0 {
                return linux_err(EBADF);
            }
            // Read includes EOF/hangup. Both directions report errors.
            for (i, mask) in [0x19, 0x0c, 2].iter().enumerate() {
                if input[i * size + byte] & bit != 0 && revents & *mask != 0 {
                    ready += 1;
                    output[i * size + byte] |= bit;
                }
            }
        }
        if ready > 0 || limit.is_some_and(|ticks| {
            waited_ticks(start) >= ticks
        }) {
            for (i, &ptr) in sets.iter().enumerate() {
                if ptr != 0 && bytes > 0 &&
                    !handlers::helpers::copy_to_user_bytes(ptr, &output[i * size..][..bytes], size) {
                    return linux_err(EFAULT);
                }
            }
            return ready;
        }
        if crate::task::scheduler::current_signal_interrupts_io() {
            return linux_err(EINTR);
        }
        if data.is_none() {
            let mut wait = data_wait::DataWait::default();
            wait.begin();
            for fd in 0..nfds as usize {
                let wanted = |set: usize| input[set * size + fd / 8] & 1 << (fd % 8) != 0;
                let events = i16::from(wanted(0)) | i16::from(wanted(1)) << 2 | i16::from(wanted(2)) << 1;
                if events != 0 {
                    if let Some(entry) = crate::task::scheduler::current_fd_get(fd as u32) {
                        wait.add(entry.kind, events);
                    }
                }
            }
            data = Some(wait);
        }
        if let Some(data) = &mut data {
            data.sleep(limit.map(|ticks| ticks.saturating_sub(waited_ticks(start))));
        }
    }
}

pub(super) fn linux_ppoll(
    fds: u64,
    nfds: u32,
    ts: u64,
    mask: u64,
    mask_size: u64,
    time32: bool,
) -> u64 {
    masked_timespec_wait(ts, time32, mask, mask_size, |ticks| {
        poll_with_deadline(fds, nfds, ticks)
    })
}

pub(super) fn linux_poll(fds_ptr: u64, nfds: u32, timeout: u64) -> u64 {
    let ms = timeout as i32;
    poll_with_deadline(fds_ptr, nfds, (ms >= 0).then(|| ms_to_ticks(ms as u64)))
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

fn poll_with_deadline(fds_ptr: u64, nfds: u32, timeout_ticks: Option<u32>) -> u64 {
    if nfds as usize > crate::task::scheduler::current_fd_limits().0.max(1024) {
        return linux_err(EINVAL);
    }
    let bytes = u64::from(nfds) * core::mem::size_of::<PollFd>() as u64;
    if nfds != 0
        && ((compat32() && fds_ptr > (1u64 << 32) - bytes)
            || !handlers::helpers::is_user_range_accessible(fds_ptr, bytes))
    {
        return linux_err(EFAULT);
    }
    // Snapshot fd/events once, before sleeping. Keep the common case on
    // the stack and avoid touching user memory on every scheduler tick.
    let count = nfds as usize;
    let mut local = [PollFd::default(); 16];
    let mut heap = Vec::new();
    let entries = if count <= local.len() {
        &mut local[..count]
    } else {
        if heap.try_reserve_exact(count).is_err() {
            return linux_err(ENOMEM);
        }
        heap.resize(count, PollFd::default());
        heap.as_mut_slice()
    };
    for (i, entry) in entries.iter_mut().enumerate() {
        *entry = unsafe { (fds_ptr as *const PollFd).add(i).read_unaligned() };
    }
    let start = wait_start();
    let mut data = None;
    let result = loop {
        if !entries.is_empty() {
            crate::net::poll();
        }
        let mut ready = 0;
        for entry in entries.iter_mut() {
            entry.revents = if entry.fd < 0 {
                0
            } else {
                linux_fd_poll_revents_for_fd(entry.fd as u32, entry.events)
            };
            if entry.revents != 0 {
                ready += 1;
            }
        }
        if ready != 0
            || timeout_ticks.is_some_and(|limit| {
                waited_ticks(start) >= limit
            })
        {
            break ready;
        }
        if crate::task::scheduler::current_signal_interrupts_io() {
            break linux_err(EINTR);
        }
        if data.is_none() {
            let mut wait = data_wait::DataWait::default();
            wait.begin();
            for entry in entries.iter().filter(|e| e.fd >= 0) {
                if let Some(open) = crate::task::scheduler::current_fd_get(entry.fd as u32) {
                    wait.add(open.kind, entry.events);
                }
            }
            data = Some(wait);
        }
        if let Some(data) = &mut data {
            data.sleep(timeout_ticks.map(|limit| limit.saturating_sub(waited_ticks(start))));
        }
    };
    // Only revents is an output. Recheck permissions after a blocking wait
    // and accept unaligned pollfd arrays on both Linux x86 ABIs.
    if nfds != 0 && !handlers::helpers::is_user_range_writable(fds_ptr, bytes) {
        return linux_err(EFAULT);
    }
    for (i, entry) in entries.iter().enumerate() {
        unsafe {
            let dst = (fds_ptr as *mut PollFd).add(i);
            core::ptr::addr_of_mut!((*dst).revents).write_unaligned(entry.revents);
        }
    }
    result
}

fn linux_fd_poll_revents_for_fd(fd: u32, events: i16) -> i16 {
    const POLLNVAL: i16 = 0x0020;

    if let Some(entry) = crate::task::scheduler::current_fd_get(fd) {
        return linux_fd_poll_revents(entry.kind, events);
    }

    POLLNVAL
}

pub(super) fn linux_fd_poll_revents(kind: crate::fs::fd_table::FdKind, events: i16) -> i16 {
    fd_readiness(kind, events).0
}

/// Return poll bits and producer/consumer generations for edge-triggered
/// watches. A new read can re-arm EPOLLOUT, a write can re-arm EPOLLIN.
pub(super) fn fd_readiness(kind: crate::fs::fd_table::FdKind, events: i16) -> (i16, u64, u32) {
    const POLLIN: i16 = 0x0001;
    const POLLOUT: i16 = 0x0004;
    const POLLERR: i16 = 0x0008;
    const POLLHUP: i16 = 0x0010;

    let ready = match kind {
        crate::fs::fd_table::FdKind::LinuxProc { file: mqueue::FD, pid, .. } => mqueue::poll(pid, events),
        #[cfg(target_arch = "x86_64")]
        crate::fs::fd_table::FdKind::LinuxProc { file: module_dev::FD, pid, .. } => module_dev::poll(pid, events),
        crate::fs::fd_table::FdKind::LinuxSocket { socket_id } => {
            return socket::socket_readiness(socket_id, events);
        }
        crate::fs::fd_table::FdKind::UnixPty { end } => {
            let (writes, reads) = end.sequence();
            return (ptmx::poll(end, events), writes, reads);
        }
        crate::fs::fd_table::FdKind::LinuxPath { .. } => 0x20, // POLLNVAL
        crate::fs::fd_table::FdKind::LinuxEvent { id } => event::poll(id, events),
        crate::fs::fd_table::FdKind::PipeRead { pipe_id } => {
            let (available, eof, writes) = crate::ipc::anon_pipe::read_status(pipe_id);
            let mut revents = if available { events & POLLIN } else { 0 };
            if eof {
                revents |= POLLHUP;
            }
            return (revents, writes as u64, 0);
        }
        crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id } => {
            let (available, _, writes) = crate::ipc::anon_pipe::read_status(pipe_id);
            let (room, _, reads) = crate::ipc::anon_pipe::write_status(pipe_id);
            let input = if available { events & POLLIN } else { 0 };
            let output = if room { events & POLLOUT } else { 0 };
            return (input | output, writes as u64, reads);
        }
        crate::fs::fd_table::FdKind::PipeWrite { pipe_id } => {
            let (room, broken, reads) = crate::ipc::anon_pipe::write_status(pipe_id);
            let mut revents = if room { events & POLLOUT } else { 0 };
            if broken {
                revents |= POLLERR;
            }
            return (revents, 0, reads);
        }
        crate::fs::fd_table::FdKind::PtySlave { pty_id } => {
            if crate::ipc::pty::slave_terminal(pty_id).is_none() {
                return (POLLERR | POLLHUP | (events & (POLLIN | POLLOUT)), 0, 0);
            }
            // Looking for input would take keys before the program chooses its mode.
            if events & POLLIN == 0 {
                return (events & POLLOUT, 0, 0);
            }
            let (readable, arrived) = crate::ipc::pty::input_state(pty_id);
            let input = if readable { events & POLLIN } else { 0 };
            return (input | events & POLLOUT, arrived, 0);
        }
        crate::fs::fd_table::FdKind::Tty if stream_input().is_some() => {
            let input = stream_input().unwrap_or(0);
            let ended = crate::ipc::pipe::is_eof_drained(input);
            let mut revents = events & POLLOUT;
            if ended || crate::ipc::pipe::bytes_available(input) != 0 {
                revents |= events & POLLIN;
            }
            if ended {
                revents |= POLLHUP;
            }
            revents
        }
        crate::fs::fd_table::FdKind::File { .. }
        | crate::fs::fd_table::FdKind::Tty
        | crate::fs::fd_table::FdKind::LinuxProc { .. }
        | crate::fs::fd_table::FdKind::LinuxFramebuffer { .. } => events & (POLLIN | POLLOUT),
        crate::fs::fd_table::FdKind::None => POLLERR,
    };
    (ready, 0, 0)
}

fn select_timeval_ticks(timeout: u64) -> Result<Option<u32>, i32> {
    if timeout == 0 {
        return Ok(None);
    }
    if !handlers::helpers::is_user_range_accessible(timeout, 16) {
        return Err(EFAULT);
    }
    let sec = unsafe { read_u64(timeout, 0) } as i64;
    let usec = unsafe { read_u64(timeout, 8) } as i64;
    if sec < 0 || !(0..1_000_000).contains(&usec) {
        return Err(EINVAL);
    }
    let ms = (sec as u64)
        .saturating_mul(1000)
        .saturating_add((usec as u64).saturating_add(999) / 1000);
    Ok(Some(ms_to_ticks(ms)))
}

pub(super) fn select_timespec_ticks(timeout: u64) -> Result<Option<u32>, i32> {
    if timeout == 0 {
        return Ok(None);
    }
    if !handlers::helpers::is_user_range_accessible(timeout, 16) {
        return Err(EFAULT);
    }
    let sec = unsafe { read_u64(timeout, 0) } as i64;
    let nsec = unsafe { read_u64(timeout, 8) } as i64;
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(EINVAL);
    }
    let ms = (sec as u64)
        .saturating_mul(1000)
        .saturating_add((nsec as u64).saturating_add(999_999) / 1_000_000);
    Ok(Some(ms_to_ticks(ms)))
}

/// Start of a wait whose limit is counted in ticks: the next full tick, so
/// that the wait never ends early.
pub(super) fn wait_start() -> u32 {
    crate::arch::hal::timer_tick_after_ns(0) as u32
}

pub(super) fn waited_ticks(start: u32) -> u32 {
    (crate::arch::hal::timer_current_ticks().wrapping_sub(start) as i32).max(0) as u32
}

pub(super) fn ms_to_ticks(ms: u64) -> u32 {
    if ms == 0 {
        return 0;
    }
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u128;
    let ticks = (ms as u128).saturating_mul(hz).saturating_add(999) / 1000;
    ticks.clamp(1, u32::MAX as u128) as u32
}

pub(super) fn linux_ioctl(fd: u32, request: u64, arg: u64) -> u64 {
    if matches!(request, 0x5450 | 0x5451) { // FIONCLEX, FIOCLEX
        if crate::task::scheduler::current_fd_get(fd).is_none() { return linux_err(EBADF); }
        crate::task::scheduler::current_fd_set_cloexec(fd, request == 0x5451);
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    if let Some(result) = kvm::ioctl(fd, request, arg) { return result; }
    #[cfg(target_arch = "x86_64")]
    if let Some(result) = module_dev::ioctl(fd, request, arg) { return result; }
    if let Some(result) = loopdev::ioctl(fd, request, arg) { return result; }
    if matches!(request, 0x8910 | 0x8912..=0x8915 | 0x8919 | 0x891b | 0x8927 | 0x8933) {
        return socket::interface_ioctl(fd, request, arg);
    }
    if request == 0xb703 { // NS_GET_NSTYPE
        return match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
            Some(crate::fs::fd_table::FdKind::LinuxProc { file, .. }) => {
                namespace_type(file).unwrap_or_else(|| linux_err(ENOTTY))
            }
            None | Some(crate::fs::fd_table::FdKind::None) => linux_err(EBADF),
            _ => linux_err(ENOTTY),
        };
    }
    if let Some(ret) = ptmx::ioctl(fd, request, arg) { return ret; }
    if let Some(ret) = linux_fb_ioctl(fd, request, arg) {
        return ret;
    }

    const TCGETS: u64 = 0x5401;
    const TCSETS: u64 = 0x5402;
    const TCSETSW: u64 = 0x5403;
    const TCSETSF: u64 = 0x5404;
    const TCGETS2: u64 = 0x802c542a;
    // The C library uses these since glibc 2.42. Speeds have no effect here.
    const TCSETS2: u64 = 0x402c542b;
    const TCSETSF2: u64 = 0x402c542d;
    const TIOCGPGRP: u64 = 0x540F;
    const TIOCSPGRP: u64 = 0x5410;
    const TIOCGWINSZ: u64 = 0x5413;
    const TIOCSWINSZ: u64 = 0x5414;
    const FIONREAD: u64 = 0x541B;
    const FIONBIO: u64 = 0x5421;
    const TIOCLINUX: u64 = 0x541C;
    if matches!(request, TCGETS | TCSETS | TCSETSW | TCSETSF | TCGETS2 | TCSETS2..=TCSETSF2
        | TIOCGPGRP | TIOCSPGRP | TIOCGWINSZ | TIOCSWINSZ | TIOCLINUX)
    {
        if let Err(errno) = require_tty(fd) {
            return linux_err(errno);
        }
    }
    match request {
        TCGETS => {
            if arg != 0 {
                if !handlers::helpers::is_user_range_accessible(arg, 36) {
                    return linux_err(EFAULT);
                }
                if let Some(pty_id) = linux_fd_pty_id(fd) {
                    let termios = crate::ipc::pty::get_termios(pty_id)
                        .unwrap_or_else(crate::ipc::pty::Termios::default);
                    linux_write_termios_value(arg, termios);
                } else {
                    linux_write_termios(arg);
                }
            }
            crate::serial_verbose_println!("lxe linux ioctl: TCGETS fd={} -> ok", fd);
            0
        }
        TCGETS2 => {
            if arg != 0 {
                if !handlers::helpers::is_user_range_accessible(arg, 44) {
                    return linux_err(EFAULT);
                }
                if let Some(pty_id) = linux_fd_pty_id(fd) {
                    let termios = crate::ipc::pty::get_termios(pty_id)
                        .unwrap_or_else(crate::ipc::pty::Termios::default);
                    linux_write_termios2_value(arg, termios);
                } else {
                    linux_write_termios2(arg);
                }
            }
            crate::serial_verbose_println!("lxe linux ioctl: TCGETS2 fd={} -> ok", fd);
            0
        }
        TCSETS | TCSETSW | TCSETSF | TCSETS2..=TCSETSF2 => {
            if arg != 0 && !handlers::helpers::is_user_range_accessible(arg, if request >= TCSETS2 { 44 } else { 36 }) {
                return linux_err(EFAULT);
            }
            if arg != 0 {
                if let Some(pty_id) = linux_fd_pty_id(fd) {
                    let termios = linux_read_termios_value(arg);
                    crate::ipc::pty::set_termios(pty_id, termios);
                }
            }
            crate::serial_verbose_println!(
                "lxe linux ioctl: TCSETS* fd={} request={:#x} -> ok",
                fd,
                request
            );
            0
        }
        TIOCGPGRP | TIOCSPGRP if linux_tty_detached() => linux_err(ENOTTY),
        TIOCGPGRP => {
            if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, 4) {
                return linux_err(EFAULT);
            }
            // Without job control the caller is in the foreground. A shell
            // stops itself with SIGTTIN if this differs from its own group.
            use crate::task::scheduler;
            let set = linux_fd_pty_id(fd).map_or(0, crate::ipc::pty::foreground);
            let group = if scheduler::linux_group_exists(set) {
                set
            } else {
                scheduler::linux_job(scheduler::linux_process_id())
                    .map_or_else(scheduler::current_tid, |job| job.pgid)
            };
            unsafe {
                write_u32(arg, 0, scheduler::linux_pid_visible(group));
            }
            0
        }
        TIOCSPGRP => {
            use crate::task::scheduler;
            let Some(bytes) = handlers::helpers::copy_user_bytes(arg, 4, 4) else {
                return linux_err(EFAULT);
            };
            let group = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
            let Some(group) = scheduler::linux_pid_native(group)
                .filter(|&group| scheduler::linux_group_exists(group))
            else {
                return linux_err(ESRCH);
            };
            if let Some(pty) = linux_fd_pty_id(fd) {
                crate::ipc::pty::set_foreground(pty, group);
            }
            0
        }
        TIOCGWINSZ => {
            if arg != 0 {
                if !handlers::helpers::is_user_range_accessible(arg, 8) {
                    return linux_err(EFAULT);
                }
                let (rows, cols) = if let Some(pty_id) = linux_fd_pty_id(fd) {
                    crate::ipc::pty::get_winsize(pty_id).unwrap_or((25, 80))
                } else {
                    let packed = handlers::sys_con_get_size();
                    ((packed & 0xFFFF) as u16, (packed >> 16) as u16)
                };
                unsafe {
                    *((arg + 0) as *mut u16) = rows;
                    *((arg + 2) as *mut u16) = cols;
                    *((arg + 4) as *mut u16) = 0;
                    *((arg + 6) as *mut u16) = 0;
                }
            }
            crate::serial_verbose_println!("lxe linux ioctl: TIOCGWINSZ fd={} -> ok", fd);
            0
        }
        TIOCSWINSZ => {
            if arg != 0 && !handlers::helpers::is_user_range_accessible(arg, 8) {
                return linux_err(EFAULT);
            }
            if arg != 0 {
                if let Some(pty_id) = linux_fd_pty_id(fd) {
                    let rows = unsafe { *((arg + 0) as *const u16) };
                    let cols = unsafe { *((arg + 2) as *const u16) };
                    let _ = crate::ipc::pty::set_winsize(pty_id, rows, cols);
                }
            }
            crate::serial_verbose_println!("lxe linux ioctl: TIOCSWINSZ fd={} -> ok", fd);
            0
        }
        FIONBIO => {
            if crate::task::scheduler::current_fd_get(fd).is_none() {
                return linux_err(EBADF);
            }
            let Some(bytes) = handlers::helpers::copy_user_bytes(arg, 4, 4) else {
                return linux_err(EFAULT);
            };
            let nonblock = bytes.iter().any(|&v| v != 0);
            crate::task::scheduler::current_fd_set_nonblock(fd, nonblock);
            event::set_nonblock(fd, nonblock);
            0
        }
        0x5452 if linux_fd_is_socket(fd) => { // FIOASYNC, see F_SETOWN
            if handlers::helpers::copy_user_bytes(arg, 4, 4).is_none() { return linux_err(EFAULT); }
            0
        }
        FIONREAD => {
            if let Some(entry) = crate::task::scheduler::current_fd_get(fd) {
                if let crate::fs::fd_table::FdKind::LinuxSocket { socket_id } = entry.kind {
                    return linux_socket_fionread(socket_id, arg);
                }
                if let crate::fs::fd_table::FdKind::PipeRead { pipe_id } | crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id } = entry.kind {
                    if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, 4) {
                        return linux_err(EFAULT);
                    }
                    unsafe {
                        write_u32(arg, 0, crate::ipc::anon_pipe::bytes_available(pipe_id));
                    }
                    return 0;
                }
                if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
                    return linux_file_fionread(global_id, arg);
                }
                if let crate::fs::fd_table::FdKind::PtySlave { pty_id } = entry.kind {
                    if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, 4) {
                        return linux_err(EFAULT);
                    }
                    unsafe {
                        write_u32(arg, 0, crate::ipc::pty::bytes_available(pty_id));
                    }
                    return 0;
                }
            }
            if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, 4) {
                return linux_err(EFAULT);
            }
            unsafe {
                write_u32(arg, 0, 0);
            }
            0
        }
        TIOCLINUX => linux_tioclinux(fd, arg),
        _ => {
            crate::serial_verbose_println!(
                "lxe linux ioctl: unsupported fd={} request={:#x}",
                fd,
                request
            );
            linux_err(ENOTTY)
        }
    }
}

/// What is left from the position to the end of a file, below 0 behind the end.
/// Java reads files with a buffer of this size.
fn linux_file_fionread(global_id: u32, arg: u64) -> u64 {
    use crate::fs::file::FileType;
    let (kind, size, position, _, _) = match crate::fs::vfs::fstat_with_metadata(global_id) {
        Ok(found) => found,
        Err(e) => return linux_fs_err(e),
    };
    let left = match kind {
        FileType::Regular => size.wrapping_sub(position) as i32,
        FileType::Directory => return linux_err(ENOTTY),
        _ => 0,
    };
    if !handlers::helpers::copy_to_user_bytes(arg, &left.to_ne_bytes(), 4) {
        return linux_err(EFAULT);
    }
    0
}

fn linux_tioclinux(fd: u32, arg: u64) -> u64 {
    const TIOCL_SETSEL: u8 = 2;
    const TIOCL_PASTESEL: u8 = 3;
    const TIOCL_UNBLANKSCREEN: u8 = 4;
    const TIOCL_SELLOADLUT: u8 = 5;
    const TIOCL_GETSHIFTSTATE: u8 = 6;
    const TIOCL_GETMOUSEREPORTING: u8 = 7;
    const TIOCL_SETVESABLANK: u8 = 10;
    const TIOCL_SETKMSGREDIRECT: u8 = 11;
    const TIOCL_GETFGCONSOLE: u8 = 12;
    const TIOCL_SCROLLCONSOLE: u8 = 13;
    const TIOCL_BLANKSCREEN: u8 = 14;
    const TIOCL_BLANKEDSCREEN: u8 = 15;
    const TIOCL_GETKMSGREDIRECT: u8 = 17;
    const TIOCL_GETBRACKETEDPASTE: u8 = 18;

    if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, 1) {
        return linux_err(EINVAL);
    }

    let subcode = unsafe { *(arg as *const u8) };
    let ret = match subcode {
        // Removed by Linux 1.1.92; modern kernels reject them.
        0 | 1 | 8 | 9 | 16 => linux_err(EINVAL),

        TIOCL_SETSEL => {
            if !handlers::helpers::is_user_range_accessible(arg, 12) {
                linux_err(EINVAL)
            } else {
                let mode = unsafe { core::ptr::read_unaligned((arg + 10) as *const u16) };
                // Mouse-reporting selection requires console mouse tracking.
                // We expose no Linux virtual-console mouse reporter yet, so
                // this submode must fail like Linux does when reporting is off.
                if (mode & 0x10) != 0 {
                    linux_err(EINVAL)
                } else {
                    0
                }
            }
        }
        TIOCL_PASTESEL => {
            // No virtual-console selection buffer is maintained. Pasting an
            // empty selection is a successful zero-byte operation.
            0
        }
        TIOCL_UNBLANKSCREEN => {
            TIOCL_BLANKED_CONSOLE.store(0, core::sync::atomic::Ordering::Relaxed);
            0
        }
        TIOCL_SELLOADLUT => {
            if handlers::helpers::is_user_range_accessible(arg, 36) {
                0
            } else {
                linux_err(EINVAL)
            }
        }
        TIOCL_GETSHIFTSTATE => {
            unsafe {
                *(arg as *mut u8) = 0;
            }
            0
        }
        TIOCL_GETMOUSEREPORTING => {
            unsafe {
                *(arg as *mut u8) = 0;
            }
            0
        }
        TIOCL_SETVESABLANK => {
            if !handlers::helpers::is_user_range_accessible(arg, 2) {
                linux_err(EINVAL)
            } else {
                let mode = unsafe { *((arg + 1) as *const u8) };
                if mode <= 2 {
                    TIOCL_VESA_BLANK_MODE.store(mode, core::sync::atomic::Ordering::Relaxed);
                    0
                } else {
                    linux_err(EINVAL)
                }
            }
        }
        TIOCL_SETKMSGREDIRECT => {
            if !handlers::helpers::is_user_range_accessible(arg, 2) {
                linux_err(EINVAL)
            } else {
                let vt = unsafe { *((arg + 1) as *const u8) };
                TIOCL_KMSG_REDIRECT.store(vt, core::sync::atomic::Ordering::Relaxed);
                0
            }
        }
        TIOCL_GETFGCONSOLE => 0,
        TIOCL_SCROLLCONSOLE => {
            if handlers::helpers::is_user_range_accessible(arg, 8) {
                0
            } else {
                linux_err(EINVAL)
            }
        }
        TIOCL_BLANKSCREEN => {
            TIOCL_BLANKED_CONSOLE.store(1, core::sync::atomic::Ordering::Relaxed);
            0
        }
        TIOCL_BLANKEDSCREEN => {
            TIOCL_BLANKED_CONSOLE.load(core::sync::atomic::Ordering::Relaxed) as u64
        }
        TIOCL_GETKMSGREDIRECT => {
            TIOCL_KMSG_REDIRECT.load(core::sync::atomic::Ordering::Relaxed) as u64
        }
        TIOCL_GETBRACKETEDPASTE => 0,
        _ => linux_err(EINVAL),
    };

    crate::serial_verbose_println!(
        "lxe linux ioctl: TIOCLINUX fd={} sub={} -> {:#x}",
        fd,
        subcode,
        ret
    );
    ret
}

pub(super) fn linux_fd_is_tty(fd: u32) -> bool {
    // A hangup changes terminal operations, but not the file type.
    matches!(require_tty(fd), Ok(()) | Err(EIO))
}

/// A terminal probe on an open pipe must distinguish it from a closed fd.
fn require_tty(fd: u32) -> Result<(), i32> {
    use crate::fs::fd_table::FdKind;
    let entry = crate::task::scheduler::current_fd_get(fd).ok_or(EBADF)?;
    match entry.kind {
        FdKind::None | FdKind::LinuxPath { .. } => Err(EBADF),
        FdKind::PtySlave { pty_id } => match crate::ipc::pty::slave_terminal(pty_id) {
            Some(true) => Ok(()),
            Some(false) => Err(ENOTTY),
            None => Err(EIO),
        },
        FdKind::UnixPty { .. } => Ok(()),
        FdKind::Tty if !crate::task::scheduler::current_tty_is_stream() => Ok(()),
        _ => Err(ENOTTY),
    }
}

/// The input pipe of a process started with plain byte streams.
fn stream_input() -> Option<u32> {
    use crate::task::scheduler as s;
    let input = s::current_thread_stdin_pipe();
    (input != 0 && s::current_thread_stdout_pipe() != 0 && s::current_thread_pty_id() == 0)
        .then_some(input)
}

fn linux_fd_pty_id(fd: u32) -> Option<u32> {
    match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
        Some(crate::fs::fd_table::FdKind::UnixPty { end }) => Some(end.id),
        Some(crate::fs::fd_table::FdKind::PtySlave { pty_id }) => Some(pty_id),
        _ => None,
    }
}

pub(super) fn linux_write_termios(arg: u64) {
    // Linux x86_64 TCGETS uses the kernel ABI termios layout:
    // 4 tcflag_t fields, one line byte, and 19 control chars = 36 bytes.
    unsafe {
        core::ptr::write_bytes(arg as *mut u8, 0, 36);
        write_u32(arg, 0, 0x0500); // ICRNL | IXON
        write_u32(arg, 4, 0x0005); // OPOST | ONLCR
        write_u32(arg, 8, 0x00bf); // B38400 | CS8 | CREAD
        write_u32(arg, 12, 0x8a3b); // ISIG | ICANON | ECHO | ECHOE | ECHOK | IEXTEN ...
        *((arg + 16) as *mut u8) = 0;
        let cc = (arg + 17) as *mut u8;
        let defaults = [
            3u8, 28, 127, 21, 4, 0, 1, 0, 17, 19, 26, 0, 18, 15, 23, 22, 0, 0, 0,
        ];
        core::ptr::copy_nonoverlapping(defaults.as_ptr(), cc, defaults.len());
    }
}

fn linux_write_termios_value(arg: u64, termios: crate::ipc::pty::Termios) {
    unsafe {
        core::ptr::write_bytes(arg as *mut u8, 0, 36);
        write_u32(arg, 0, termios.iflag);
        write_u32(arg, 4, termios.oflag);
        write_u32(arg, 8, termios.cflag);
        write_u32(arg, 12, termios.lflag);
        *((arg + 16) as *mut u8) = termios.line;
        core::ptr::copy_nonoverlapping(
            termios.cc.as_ptr(),
            (arg + 17) as *mut u8,
            termios.cc.len(),
        );
    }
}

fn linux_write_termios2(arg: u64) {
    linux_write_termios(arg);
    unsafe {
        write_u32(arg, 36, 38400);
        write_u32(arg, 40, 38400);
    }
}

fn linux_write_termios2_value(arg: u64, termios: crate::ipc::pty::Termios) {
    linux_write_termios_value(arg, termios);
    unsafe {
        write_u32(arg, 36, 38400);
        write_u32(arg, 40, 38400);
    }
}

fn linux_read_termios_value(arg: u64) -> crate::ipc::pty::Termios {
    let mut cc = [0u8; 19];
    unsafe {
        core::ptr::copy_nonoverlapping((arg + 17) as *const u8, cc.as_mut_ptr(), cc.len());
        crate::ipc::pty::Termios {
            iflag: *((arg + 0) as *const u32),
            oflag: *((arg + 4) as *const u32),
            cflag: *((arg + 8) as *const u32),
            lflag: *((arg + 12) as *const u32),
            line: *((arg + 16) as *const u8),
            cc,
        }
    }
}
