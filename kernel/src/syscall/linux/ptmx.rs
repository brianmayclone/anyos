//! Linux Unix98 PTY filesystem, ioctl and descriptor ABI.

use super::*;
use crate::fs::fd_table::{FdEntry, FdFlags, FdKind};
use crate::ipc::pty::{Endpoint, EndpointError, Instance};
use crate::task::scheduler;
use alloc::format;

fn errno(e: EndpointError) -> i32 {
    match e {
        EndpointError::Access => EACCES,
        EndpointError::Missing => ENOENT,
        EndpointError::Locked | EndpointError::Hangup => EIO,
        EndpointError::Exhausted => 28, // ENOSPC
        EndpointError::WouldBlock => EAGAIN,
    }
}

fn node(path: &str) -> Option<(Instance, bool, u32)> {
    if let Some(id) = bound(path) {
        return Some((Instance::DEFAULT, false, id));
    }
    let name = path.rsplit('/').next()?;
    if name != "ptmx" && (name.is_empty() || !name.as_bytes().iter().all(u8::is_ascii_digit)) {
        return None;
    }
    let abs = linux_strip_rootfs(path);
    let native = format!("{}{}", current_linux_rootfs(), abs);
    let instance = if let Some((ram, relative)) = crate::fs::vfs::tmpfs::volume(&native) {
        if let Some(instance) = ram.quota.devpts {
            if relative.strip_prefix('/')? != name {
                return None;
            }
            instance
        } else if ram.quota.devtmpfs && abs == "/dev/ptmx" {
            let pts = format!("{}/dev/pts", current_linux_rootfs());
            crate::fs::vfs::tmpfs::volume(&pts)
                .and_then(|(v, _)| v.quota.devpts)
                .unwrap_or(Instance::DEFAULT)
        } else if ram.quota.devtmpfs && abs.strip_prefix("/dev/pts/") == Some(name) {
            Instance::DEFAULT
        } else {
            return None;
        }
    } else {
        let visible = mounts::pseudo(&abs);
        if visible != "/dev/ptmx" && visible.strip_prefix("/dev/pts/") != Some(name) {
            return None;
        }
        Instance::DEFAULT
    };
    if name == "ptmx" {
        return Some((instance, true, 0));
    }
    if name.len() > 1 && name.starts_with('0') {
        return None;
    }
    Some((
        instance,
        false,
        instance.lookup(name.parse().ok()?).unwrap_or(u32::MAX),
    ))
}

/// The terminal of a Linux program that a sandbox shows under another name,
/// such as `/dev/console`. Its own `/dev/pts` has other terminals.
fn bound(path: &str) -> Option<u32> {
    let abs = linux_strip_rootfs(path);
    let visible = mounts::pseudo(&abs);
    (visible != abs.as_str()).then(|| shared(&visible)).flatten()
}

/// These numbers are never used again, so a name kept after the end of its
/// terminal does not lead to a new one.
fn shared(visible: &str) -> Option<u32> {
    let name = visible.strip_prefix("/dev/pts/")?;
    if name.starts_with('0') || !name.as_bytes().iter().all(u8::is_ascii_digit) {
        return None;
    }
    Instance::DEFAULT.lookup(name.parse().ok()?)
}

/// The terminal of an anyOS window behind a path, called `/dev/pts/N` like
/// those of Linux programs. Programs such as tmux refuse the name `/dev/tty`.
/// Both kinds share one count, so a number names one terminal.
fn window(path: &str) -> Option<u32> {
    let abs = linux_strip_rootfs(path);
    let visible = mounts::pseudo(&abs);
    let name = visible.strip_prefix("/dev/pts/")?;
    if name.starts_with('0') || !name.as_bytes().iter().all(u8::is_ascii_digit) {
        return None;
    }
    // In a file system of its own only a bound terminal is this one.
    let native = format!("{}{}", current_linux_rootfs(), abs);
    if visible == abs.as_str() && crate::fs::vfs::tmpfs::volume(&native).is_some_and(|(v, _)| !v.quota.devtmpfs) {
        return None;
    }
    name.parse().ok().filter(|&id| crate::ipc::pty::has_window(id))
}

/// A sandbox gives its programs the terminal it was started in. That of a
/// Linux program, such as tmux, keeps its owner and mode under each name.
pub(super) fn bindable(visible: &str) -> bool {
    shared(visible).is_some() || visible.strip_prefix("/dev/pts/").and_then(|name| name.parse().ok())
        .is_some_and(|id| id == scheduler::current_thread_pty_id() && crate::ipc::pty::has_window(id))
}

/// Opens the native device, as for a bound /dev/null. Every path in the root
/// of a sandbox can lead to a /dev/pts that has no such file.
fn name_only(path: &str, flags: u64) -> u64 {
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    opath::open_as("/dev/console", flags, Some(linux_strip_rootfs(path))).map_or_else(linux_err, u64::from)
}

fn open_window(path: &str, id: u32, flags: u64) -> u64 {
    if flags & 3 == 3 {
        return linux_err(EINVAL);
    }
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    if flags & opath::O_PATH != 0 {
        return name_only(path, flags);
    }
    if flags & 0o300 == 0o300 {
        return linux_err(EEXIST);
    }
    // The window of another program is reached by its descriptor only.
    if id != scheduler::current_thread_pty_id() {
        return linux_err(EACCES);
    }
    let flags = FdFlags { cloexec: flags & 0o2000000 != 0, nonblock: flags & 0o4000 != 0 };
    scheduler::current_fd_alloc_flags(FdKind::PtySlave { pty_id: id }, flags).map_or(linux_err(24), u64::from)
}

/// Descriptor and path tell the same, so that ttyname() finds the name.
pub(super) fn stat_window(id: u32, ptr: u64, extended: bool) -> u64 {
    let owner = (scheduler::current_thread_uid(), scheduler::current_thread_gid());
    put_stat(false, Instance::DEFAULT, id, owner, ptr, extended)
}

fn permits(uid: u16, gid: u16, mode: u16, want: u16) -> bool {
    let me = scheduler::current_thread_uid();
    let shift = if me == uid {
        6
    } else if scheduler::current_thread_gid() == gid || crate::task::scheduler::linux_group_member(gid as u32).unwrap_or(false) {
        3
    } else {
        0
    };
    me == 0 || (mode >> shift) & want == want
}

fn install(instance: Instance, master: bool, id: u32, flags: u64) -> u64 {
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
    let gid = scheduler::current_thread_gid();
    let mask = match access {
        0 => 1,
        1 => 2,
        _ => 3,
    };
    let result = if master {
        if !devices::allowed(false, 5, 2, mask) {
            return linux_err(EPERM);
        }
        let want = match access {
            0 => 4,
            1 => 2,
            _ => 6,
        };
        if !permits(0, 0, instance.ptmxmode, want) {
            return linux_err(EACCES);
        }
        Endpoint::create(instance, uid, gid, access)
    } else {
        let Some((_, group, _, number)) = Endpoint::owner(id, true) else {
            return linux_err(ENOENT);
        };
        if !devices::allowed(false, 136, number, mask) {
            return linux_err(EPERM);
        }
        // Check membership before taking the PTY lock. The open path
        // compares the group number again if ownership changed meanwhile.
        let member = gid == group || scheduler::linux_group_member(group as u32).unwrap_or(false);
        Endpoint::open(id, uid, group, member, access)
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
        Some(fd) => {
            if !master && flags & 0x100 == 0 { // O_NOCTTY
                claim(end);
            }
            fd as u64
        }
        None => {
            end.decref();
            linux_err(24)
        } // EMFILE
    }
}

fn claim(end: Endpoint) -> bool {
    let Some(job) = scheduler::linux_job(scheduler::current_tid()) else { return false };
    job.detached && job.sid == scheduler::linux_process_id() && end.claim(job.sid, job.pgid)
}

pub(super) fn open_controlling(flags: u64) -> Option<u64> {
    let job = scheduler::linux_job(scheduler::current_tid())?;
    let (id, _) = Endpoint::controlling(job.sid)?;
    let (_, _, instance, _) = Endpoint::owner(id, true)?;
    Some(install(instance, false, id, flags | 0x100))
}

pub(super) fn open(path: &str, flags: u64) -> Option<u64> {
    if let Some(id) = window(path) {
        return Some(open_window(path, id, flags));
    }
    let (instance, master, id) = node(path)?;
    if mounts::disk_flags(path) & mounts::MS_NODEV as u32 != 0 {
        return Some(linux_err(EACCES));
    }
    if flags & opath::O_PATH != 0 {
        return Some(match id {
            _ if master => linux_err(EOPNOTSUPP),
            u32::MAX => linux_err(ENOENT),
            _ => name_only(path, flags),
        });
    }
    Some(install(instance, master, id, flags))
}

/// Only live Unix98 slaves have mutable attributes. The master device
/// and window terminals are not ordinary slave nodes.
pub(super) fn slave_id(path: &str) -> Option<u32> {
    let name = path.rsplit('/').next()?;
    if !name.as_bytes().first()?.is_ascii_digit() || !scheduler::current_thread_abi().is_linux() {
        return None;
    }
    let (_, master, id) = node(path)?;
    (!master && window(path).is_none()).then_some(id)
}

pub(super) fn access(path: &str, mode: u64) -> Option<u64> {
    if let Some(id) = window(path) {
        let own = id == scheduler::current_thread_pty_id();
        return Some(if mode & 1 == 0 && (own || mode == 0) { 0 } else { linux_err(EACCES) });
    }
    let (instance, master, id) = node(path)?;
    let (uid, gid, bits) = if master {
        (0, 0, instance.ptmxmode)
    } else {
        let Some((uid, gid, instance, _)) = Endpoint::owner(id, true) else {
            return Some(linux_err(ENOENT));
        };
        (uid, gid, instance.mode)
    };
    Some(if mode & 1 == 0 && permits(uid, gid, bits, mode as u16) {
        0
    } else {
        linux_err(EACCES)
    })
}

pub(super) fn stat_path(path: &str, ptr: u64, extended: bool) -> Option<u64> {
    if let Some(id) = window(path) {
        return Some(stat_window(id, ptr, extended));
    }
    let (instance, master, id) = node(path)?;
    Some(stat_node(master, id, Some(instance), ptr, extended))
}

pub(super) fn stat(master: bool, id: u32, ptr: u64, extended: bool) -> u64 {
    stat_node(master, id, None, ptr, extended)
}

fn stat_node(master: bool, id: u32, path: Option<Instance>, ptr: u64, extended: bool) -> u64 {
    let (uid, gid, instance, number) = if let (true, Some(mount)) = (master, path) {
        (0, 0, mount, 0)
    } else {
        let Some((uid, gid, instance, n)) = Endpoint::owner(id, path.is_some()) else {
            return linux_err(ENOENT);
        };
        if master {
            (0, 0, instance, 0)
        } else {
            (uid, gid, instance, n)
        }
    };
    put_stat(master, instance, number, (uid, gid), ptr, extended)
}

fn put_stat(master: bool, instance: Instance, number: u32, (uid, gid): (u16, u16), ptr: u64, extended: bool) -> u64 {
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
        (5, 2, instance.ptmxmode as u32, 2)
    } else {
        (136, number, instance.mode as u32, 3 + number as u64)
    };
    if extended {
        write_linux_statx(
            ptr,
            instance.dev as u64,
            ino,
            2,
            0,
            uid as u32,
            gid as u32,
            mode,
            0,
        );
        unsafe {
            write_u32(ptr, 128, major);
            write_u32(ptr, 132, minor);
        }
    } else {
        write_linux_stat(
            ptr,
            instance.dev as u64,
            ino,
            2,
            0,
            uid as u32,
            gid as u32,
            mode,
            0,
        );
        let device = (major as u64) << 8 | (minor as u64 & 255) | ((minor as u64 & !255) << 12);
        unsafe {
            write_u64(ptr, if compat32() { 32 } else { 40 }, device);
        }
    }
    0
}

pub(super) fn poll(end: Endpoint, events: i16) -> i16 {
    let Some((_, read, write, hup, control)) = end.status() else {
        return 0x20;
    };
    let mut result = 0;
    if control {
        result |= events & 2; // POLLPRI for pending master control packets.
    }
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
                    return linux_err(super::ERESTARTSYS);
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
        0x80045438 if end.master => end.packet(None)? as u32, // TIOCGPKT
        0x5420 if end.master => { // TIOCPKT
            let Some(bytes) = handlers::helpers::copy_user_bytes(arg, 4, 4) else {
                return Some(linux_err(EFAULT));
            };
            let enable = bytes.iter().any(|b| *b != 0);
            return Some(if end.packet(Some(enable)).is_some() { 0 } else { linux_err(EBADF) });
        }
        0x80045430 if end.master => Endpoint::owner(end.id, false)?.3, // TIOCGPTN
        0x80045439 if end.master => end.lock(None)? as u32,            // TIOCGPTLCK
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
        0x5441 if end.master => {
            return Some(install(
                Endpoint::owner(end.id, false)?.2,
                false,
                end.id,
                arg,
            ))
        } // TIOCGPTPEER
        0x541b => end.status()?.0 as u32, // FIONREAD
        0x540e => return Some(if claim(end) { 0 } else { linux_err(EPERM) }),
        0x540f | 0x5410 => {
            let job = scheduler::linux_job(scheduler::current_tid())?;
            let Some((id, pgid)) = Endpoint::controlling(job.sid) else {
                return Some(linux_err(ENOTTY));
            };
            if id != end.id { return Some(linux_err(ENOTTY)); }
            if req == 0x5410 {
                let Some(bytes) = handlers::helpers::copy_user_bytes(arg, 4, 4) else {
                    return Some(linux_err(EFAULT));
                };
                let group = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
                let Some(group) = scheduler::linux_pid_native(group) else {
                    return Some(linux_err(EPERM));
                };
                if !scheduler::linux_job(group).is_some_and(|t| t.sid == job.sid && t.pgid == group) {
                    return Some(linux_err(EPERM));
                }
                return Some(if end.foreground(job.sid, group) { 0 } else { linux_err(ENOTTY) });
            }
            scheduler::linux_pid_visible(pgid)
        }
        0x5401 | 0x802c542a | 0x5413 => {
            let n = match req {
                0x5401 => 36,
                0x5413 => 8,
                _ => 44,
            };
            return (!handlers::helpers::is_user_range_writable(arg, n)).then(|| linux_err(EFAULT));
        }
        0x5402..=0x5404 | 0x402c542b..=0x402c542d | 0x5414 if arg == 0 => return Some(linux_err(EFAULT)),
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
