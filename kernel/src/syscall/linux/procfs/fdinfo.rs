//! Descriptor metadata used to identify mount boundaries without exporting file handles.
use super::*;
use crate::{
    fs::{fd_table::FdKind, vfs},
    task::scheduler,
};

pub(super) const DIR: u16 = 150;
pub(super) const ENTRY: u16 = 151;

// Use the same numbering as private_mounts. A mount's internal ID survives
// reordering of the table and must never be treated as its display index.
fn mount_number(path: &str, procfs: bool) -> Option<usize> {
    if let Some(ns) = mounts::current() {
        let table = ns.bindings.lock();
        if let Some((i, bind)) = table
            .iter()
            .enumerate()
            .filter(|(_, b)| b.target.as_ref() == "/" || linux_path_under_rootfs(&b.target, path))
            .max_by_key(|(_, b)| b.target.len())
        {
            if bind.target.as_ref() == "/dev" && bind.ram.as_ref().is_some_and(|v| v.quota.devtmpfs)
                && linux_path_under_rootfs("/dev/shm", path) {
                return Some(3 + 2 * mounts::MAX_BINDS);
            }
            if procfs && bind.source.as_ref() == "/" {
                return Some(i + 3 + mounts::MAX_BINDS);
            }
            return Some(if bind.target.as_ref() == "/" {
                1
            } else {
                i + 3
            });
        }
        drop(table);
        if procfs {
            return Some(2);
        }
        if linux_path_under_rootfs("/dev/shm", path) && mounts::initial_shm().is_some() {
            return Some(3 + 2 * mounts::MAX_BINDS);
        }
        return Some(1);
    }
    let table = vfs::list_mounts();
    if procfs {
        return Some(table.len().max(1) + 1);
    }
    if linux_path_under_rootfs("/dev/shm", path) && mounts::initial_shm().is_some() {
        return Some(table.len().max(1) + 2);
    }
    let native = format!("{}{}", current_linux_rootfs(), path);
    Some(
        table
            .iter()
            .enumerate()
            .filter(|(_, (p, _, _))| p == "/" || linux_path_under_rootfs(p, &native))
            .max_by_key(|(_, (p, _, _))| p.len())
            .map_or(1, |(i, _)| i + 1),
    )
}

pub(super) fn content(packed: u32) -> Option<String> {
    let (pid, fd) = unpack_proc_fd(packed);
    if !scheduler::linux_owns_fds(pid) {
        return None;
    }
    let entry = scheduler::thread_fd_get(pid, fd)?;
    let (position, path, ino, procfs) = match entry.kind {
        FdKind::LinuxPath { id } => {
            let path = opath::attached_path(id, false).ok()?;
            (
                0,
                linux_strip_rootfs(&path),
                linux_stat_identity(&path).1,
                false,
            )
        }
        FdKind::File { global_id } => {
            let path = vfs::get_fd_path(global_id).ok()?;
            let (_, _, pos, _) = vfs::fstat(global_id).ok()?;
            (
                pos,
                linux_strip_rootfs(&path),
                linux_stat_identity(&path).1,
                false,
            )
        }
        FdKind::LinuxProc {
            file,
            pid,
            position,
            ..
        } if devices::mounted(file) => {
            let kind = file & !(PROC_WRITEONLY | PROC_WRITABLE);
            let path = devices::path(kind, pid)?;
            (
                position as u64,
                path,
                ((pid as u64) << 16) | kind as u64,
                false,
            )
        }
        FdKind::LinuxProc {
            file,
            pid,
            position,
            mount,
        } if !devices::mounted(file) && !loopdev::is_device(file) => {
            let path = linux_proc_fd_path(file, pid).unwrap_or_else(|| String::from("/proc"));
            (
                position as u64,
                mounts::proc_alias(mount, path)?,
                proc_inode(file, pid),
                true,
            )
        }
        _ => return None,
    };
    let mount = if linux_path_under_rootfs("/sys/fs/cgroup/devices", &path) {
        45001
    } else if linux_path_under_rootfs(devices::SERVICE, &path) {
        45002
    } else if linux_path_under_rootfs(devices::PIDS, &path) {
        45003
    } else if linux_path_under_rootfs(devices::CPUACCT, &path) {
        45004
    } else if linux_path_under_rootfs(devices::CPU, &path) {
        45005
    } else if linux_path_under_rootfs(devices::MOUNT, &path) {
        45000
    } else if linux_path_under_rootfs("/sys", &path) {
        44999
    } else {
        mount_number(&path, procfs)?
    };
    if scheduler::current_fd_get(fd)?.kind != entry.kind {
        return None;
    }
    let flags = io::linux_fcntl(fd, 3, 0) | if entry.flags.cloexec { 0o2000000 } else { 0 };
    if flags > u32::MAX as u64 {
        return None;
    }
    Some(format!(
        "pos:\t{position}\nflags:\t0{flags:o}\nmnt_id:\t{mount}\nino:\t{ino}\n"
    ))
}
