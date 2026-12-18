//! Linux Unix98 PTY filesystem, ioctl and descriptor ABI.

use super::*;
use crate::fs::fd_table::{FdEntry, FdFlags, FdKind};
use crate::ipc::pty::{Endpoint, EndpointError};
use crate::task::scheduler;

fn errno(e: EndpointError) -> i32 {
    match e {
        EndpointError::Access => EACCES,
        EndpointError::Missing => ENOENT,
        EndpointError::Locked | EndpointError::Hangup => EIO,
        EndpointError::Exhausted => 28, // ENOSPC
        EndpointError::WouldBlock => EAGAIN,
    }
}

fn node(path: &str) -> Option<(bool, u32)> {
    if matches!(path, "/dev/ptmx" | "/dev/pts/ptmx") {
        return Some((true, 0));
    }
    let number = path.strip_prefix("/dev/pts/")?;
    if number.starts_with('0') || !number.as_bytes().iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some((false, number.parse().ok()?))
}

fn install(master: bool, id: u32, flags: u64) -> u64 {
    let access = (flags & 3) as u8;
    if access == 3 {
        return linux_err(EINVAL);
    }
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    if flags & opath::O_PATH != 0 {
        return linux_err(EOPNOTSUPP);
    }
    if flags & 0o300 == 0o300 {
        return linux_err(EEXIST);
    }
    let uid = scheduler::current_thread_uid();
    let result = if master {
        Endpoint::create(uid, scheduler::current_thread_gid(), access)
    } else {
        Endpoint::open(id, uid, access)
    };
    let end = match result {
        Ok(end) => end,
        Err(e) => return linux_err(errno(e)),
    };
    let entry = FdEntry {
        kind: FdKind::UnixPty { end },
        flags: FdFlags {
            cloexec: flags & 0o2000000 != 0,
            nonblock: flags & 0o4000 != 0,
        },
    };
    match scheduler::current_fd_install(entry) {
        Some(fd) => fd as u64,
        None => {
            end.decref();
            linux_err(24)
        } // EMFILE
    }
}

pub(super) fn open(path: &str, flags: u64) -> Option<u64> {
    let (master, id) = node(path)?;
    Some(install(master, id, flags))
}

fn owner(master: bool, id: u32, by_path: bool) -> Option<(u16, u16)> {
    if master {
        Some((0, 0))
    } else {
        Endpoint::owner(id, by_path)
    }
}

pub(super) fn access(path: &str, mode: u64) -> Option<u64> {
    if !path.contains("/dev/pt") {
        return None;
    }
    let (master, id) = node(&mounts::pseudo(&linux_strip_rootfs(path)))?;
    let Some((uid, _)) = owner(master, id, true) else {
        return Some(linux_err(ENOENT));
    };
    let me = scheduler::current_thread_uid();
    Some(
        if mode & 1 != 0 || (!master && mode != 0 && me != 0 && me != uid) {
            linux_err(EACCES)
        } else {
            0
        },
    )
}

pub(super) fn stat_path(path: &str, ptr: u64, extended: bool) -> Option<u64> {
    if !path.contains("/dev/pt") {
        return None;
    }
    let (master, id) = node(&mounts::pseudo(&linux_strip_rootfs(path)))?;
    Some(stat(master, id, true, ptr, extended))
}

pub(super) fn stat(master: bool, id: u32, by_path: bool, ptr: u64, extended: bool) -> u64 {
    let Some((uid, gid)) = owner(master, id, by_path) else {
        return linux_err(ENOENT);
    };
    let size = if extended {
        256
    } else if compat32() {
        96
    } else {
        144
    };
    if !handlers::helpers::is_user_range_writable(ptr, size) {
        return linux_err(EFAULT);
    }
    let (major, minor, mode, ino) = if master {
        (5, 2, 0o666, 2)
    } else {
        (136, id, 0o600, 3 + id as u64)
    };
    if extended {
        write_linux_statx(ptr, 0, ino, 2, 0, uid as u32, gid as u32, mode, 0);
        unsafe {
            write_u32(ptr, 128, major);
            write_u32(ptr, 132, minor);
        }
    } else {
        write_linux_stat(ptr, 0, ino, 2, 0, uid as u32, gid as u32, mode, 0);
        let device = (major as u64) << 8 | (minor as u64 & 255) | ((minor as u64 & !255) << 12);
        unsafe {
            write_u64(ptr, if compat32() { 32 } else { 40 }, device);
        }
    }
    0
}

pub(super) fn poll(end: Endpoint, events: i16) -> i16 {
    let Some((_, read, write, hup)) = end.status() else {
        return 0x20;
    };
    let mut result = 0;
    if read || (hup && !end.master) {
        result |= events & 1;
    }
    if write && (!hup || end.master) {
        result |= events & 4;
    }
    if hup {
        result |= 16;
    }
    result
}

pub(super) fn transfer(end: Endpoint, ptr: u64, len: u64, nonblock: bool, write: bool) -> u64 {
    if (write && end.access == 0) || (!write && end.access == 1) {
        return linux_err(EBADF);
    }
    if len == 0 {
        return 0;
    }
    let n = len.min(4096) as usize;
    let mut buf = if write {
        let Some(data) = handlers::helpers::copy_user_bytes(ptr, n, 4096) else {
            return linux_err(EFAULT);
        };
        data
    } else {
        if !handlers::helpers::is_user_range_writable(ptr, n as u64) {
            return linux_err(EFAULT);
        }
        alloc::vec![0u8;n]
    };
    loop {
        let result = if write {
            end.write(&buf)
        } else {
            end.read(&mut buf)
        };
        match result {
            Ok(count) => {
                if !write
                    && count != 0
                    && !handlers::helpers::copy_to_user_bytes(ptr, &buf[..count], 4096)
                {
                    return linux_err(EFAULT);
                }
                return count as u64;
            }
            Err(EndpointError::WouldBlock) if !nonblock => {
                if scheduler::current_signal_interrupts_io() {
                    return linux_err(EINTR);
                }
                scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
            }
            Err(e) => return linux_err(errno(e)),
        }
    }
}

pub(super) fn ioctl(fd: u32, req: u64, arg: u64) -> Option<u64> {
    let FdKind::UnixPty { end } = scheduler::current_fd_get(fd)?.kind else {
        return None;
    };
    let value = match req {
        0x80045430 if end.master => end.id,                 // TIOCGPTN
        0x80045439 if end.master => end.lock(None)? as u32, // TIOCGPTLCK
        0x40045431 if end.master => {
            let Some(bytes) = handlers::helpers::copy_user_bytes(arg, 4, 4) else {
                return Some(linux_err(EFAULT));
            };
            return Some(if end.lock(Some(bytes.iter().any(|b| *b != 0))).is_some() {
                0
            } else {
                linux_err(EBADF)
            });
        }
        0x5441 if end.master => return Some(install(false, end.id, arg)), // TIOCGPTPEER
        0x541b => end.status()?.0 as u32,                                 // FIONREAD
        0x540f | 0x5410 | 0x540e => return Some(linux_err(ENOTTY)), // no controlling process group
        0x5401 | 0x802c542a | 0x5413 => {
            let n = match req {
                0x5401 => 36,
                0x5413 => 8,
                _ => 44,
            };
            return (!handlers::helpers::is_user_range_writable(arg, n)).then(|| linux_err(EFAULT));
        }
        0x5402..=0x5404 | 0x5414 if arg == 0 => return Some(linux_err(EFAULT)),
        _ => return None,
    };
    Some(
        if handlers::helpers::copy_to_user_bytes(arg, &value.to_ne_bytes(), 4) {
            0
        } else {
            linux_err(EFAULT)
        },
    )
}
