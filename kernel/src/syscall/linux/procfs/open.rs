//! Opening files of /proc, and opening a file again through /proc/PID/fd or exe.
use super::*;

pub(in crate::syscall::linux) fn linux_open_proc_file(abs: &str, file: u16, pid: u32, linux_flags: u64) -> u64 {
    open_proc_file_on(abs, file, pid, linux_flags, mounts::proc_mount_id(abs))
}

pub(super) fn open_proc_file_on(abs: &str, file: u16, pid: u32, linux_flags: u64, mount: u32) -> u64 {
    if matches!(file, mqueue::ENTRY | mqueue::DIR) { return mqueue::open_entry(abs, file, pid, linux_flags); }
    if devices::mounted(file) { return devices::open(abs, file, pid, linux_flags); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD { return kvm::open(linux_flags); }
    #[cfg(target_arch = "x86_64")]
    if module_dev::owns(file) { return module_dev::open(pid, linux_flags); }
    if loopdev::is_device(file) { return loopdev::open(file, pid, linux_flags); }
    let mut flags = map_open_flags(linux_flags);
    if file == LINUX_DEV_URANDOM {
        // As for every device, creating or truncating it has no effect.
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
        flags &= !(4 | 8);
    }
    if linux_flags & 3 != 0 && mounts::readonly_proc(mount) { return linux_err(30); } // EROFS
    let mapping = matches!(file, LINUX_PROC_UID_MAP | LINUX_PROC_GID_MAP | LINUX_PROC_SETGROUPS | LINUX_DEV_URANDOM);
    if file == OOM_ADJ {
        if linux_flags & 3 == 3 { return linux_err(EINVAL); }
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
        if linux_flags & opath::O_PATH != 0 { return linux_err(EOPNOTSUPP); }
        if crate::task::scheduler::linux_oom_adjustment(pid, None).is_none() {
            return linux_err(EACCES);
        }
    } else if file == LINUX_PROC_PID_COMM && linux_flags & 3 != 0 && can_rename(pid) {
        if linux_flags & 3 == 3 { return linux_err(EINVAL); }
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
    } else if matches!(file, IP_FORWARD | PING_RANGE) {
        // sysctl accepts O_CREAT | O_TRUNC on an existing entry.
        let allowed = if file == PING_RANGE { can_set_ping() } else { can_route() };
        if (linux_flags & 3 != 0 && !allowed) || linux_flags & 3 == 3 {
            return linux_err(EACCES);
        }
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
        if linux_flags & opath::O_PATH != 0 { return linux_err(EOPNOTSUPP); }
    } else if flags & 4 != 0 || (!mapping && flags & (1 | 8) != 0) || linux_flags & 3 == 3 {
        return linux_err(EACCES);
    }
    // Writable descriptors are bound to the opening namespace, not to
    // whichever namespace the user of a duplicated descriptor is now in.
    let file = if flags & 1 != 0 {
        file | PROC_WRITABLE | if linux_flags & 3 == 1 { PROC_WRITEONLY } else { 0 }
    } else { file };
    if matches!(file, objects::UTS | objects::IPC) && !objects::pin(file, pid) {
        return linux_err(ENOENT);
    }
    if file == LINUX_PROC_NS_NET {
        if let Err(errno) = netns::acquire(pid) {
            return linux_err(errno);
        }
    }
    let fd =
        match crate::task::scheduler::current_fd_alloc(crate::fs::fd_table::FdKind::LinuxProc {
            file,
            pid,
            position: 0,
            mount,
        }) {
            Some(fd) => fd,
            None => {
                release_proc_fd(file, pid);
                return linux_err(EMFILE);
            }
        };
    if (linux_flags & 0o2000000) != 0 {
        crate::task::scheduler::current_fd_set_cloexec(fd, true);
    }
    if super::trace::enabled() {
        crate::serial_verbose_println!("lxe linux open-proc: ok linux='{}' fd={}", abs, fd);
    }
    fd as u64
}

#[cfg(target_arch = "x86_64")]
pub(in crate::syscall::linux) fn anonymous_executable(tid: u32) -> Option<crate::fs::vfs::shm::Executable> {
    use crate::task::scheduler;
    if !scheduler::linux_owns_fds(tid) {
        return None;
    }
    let pd = scheduler::current_thread_page_directory()?;
    let mut image = None;
    crate::memory::vma::edit_maps(pd, |maps| image = maps.executable.clone());
    image
}

#[cfg(target_arch = "x86_64")]
fn open_anonymous_readonly(exe: crate::fs::vfs::shm::Executable, flags: u64) -> u64 {
    use crate::fs::{fd_table::{FdFlags, FdKind}, vfs};
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    let global_id = match exe.reopen() {
        Ok(id) => id,
        Err(errno) => return linux_fs_err(errno),
    };
    let bits = FdFlags { cloexec: flags & 0o2000000 != 0, nonblock: flags & 0o4000 != 0 };
    match crate::task::scheduler::current_fd_alloc_flags(FdKind::File { global_id }, bits) {
        Some(fd) => fd as u64,
        None => {
            vfs::decref(global_id);
            linux_err(EMFILE)
        }
    }
}

/// Open the file behind a descriptor once more. None for what is not a file.
#[cfg(target_arch = "x86_64")]
fn reopen_file(global_id: u32, linux_flags: u64) -> Option<u64> {
    use crate::fs::{fd_table::{FdFlags, FdKind}, file::FileFlags, vfs};
    let access = linux_flags & 3;
    let flags = FileFlags {
        read: access != 1,
        write: access != 0,
        append: linux_flags & 0o2000 != 0,
        create: false,
        truncate: linux_flags & 0o1000 != 0 && access != 0,
        sync: linux_flags & 0o10000 != 0,
    };
    if linux_flags & 0o200000 != 0 {
        return None;
    }
    let new = match vfs::ofd::reopen(global_id, flags)? {
        Ok(new) => new,
        Err(crate::fs::vfs::FsError::PermissionDenied) => {
            // More than the descriptor allows: only by name, as for any
            // other program, and only inside of the own root.
            let path = vfs::get_fd_path(global_id).ok().filter(|p| linux_path_under_rootfs(&current_linux_rootfs(), p));
            let Some(path) = path else { return Some(linux_err(EACCES)) };
            return Some(linux_open_linux_path(&linux_strip_rootfs(&path), linux_flags & !0o100, 0));
        }
        Err(error) => return Some(linux_fs_err(error)),
    };
    let bits = FdFlags { cloexec: linux_flags & 0o2000000 != 0, nonblock: linux_flags & 0o4000 != 0 };
    Some(match crate::task::scheduler::current_fd_alloc_flags(FdKind::File { global_id: new }, bits) {
        Some(fd) => fd as u64,
        None => {
            vfs::decref(new);
            linux_err(EMFILE)
        }
    })
}

#[cfg(target_arch = "x86_64")]
pub(super) fn stat_anonymous_exe(exe: crate::fs::vfs::shm::Executable, ptr: u64, extended: bool) -> u64 {
    let size = exe.file.data.lock().object.size;
    let write = if extended { write_linux_statx } else { write_linux_stat };
    write(ptr, crate::fs::vfs::shm::DEVICE as u64, exe.file.ino, 0, size,
          handlers::sys_getuid(), handlers::sys_getgid(), linux_visible_mode(0, exe.mode as u32), 0);
    0
}

/// Use the loader's executable name, never argv[0]. Resolve it through
/// the caller's LXE root and mount table, just like a self-exec.
pub(in crate::syscall::linux) fn executable_path(tid: u32) -> Result<String, i32> {
    use crate::task::scheduler;
    if !scheduler::linux_owns_fds(tid) {
        return Err(EACCES);
    }
    let exe = scheduler::thread_linux_exe(tid).ok_or(ENOENT)?;
    if !exe.starts_with('/') {
        return Err(ENOENT);
    }
    let path = crate::fs::path::normalize(&exe);
    if linux_path_under_rootfs("/proc", &mounts::pseudo(&path)) {
        return Err(ENOENT);
    }
    Ok(path)
}

pub(in crate::syscall::linux) fn linux_open_proc_fd_entry(
    abs: &str,
    file: u16,
    packed: u32,
    linux_flags: u64,
) -> Option<u64> {
    const O_NOFOLLOW: u64 = 0o400000;
    if matches!(file, LINUX_PROC_PID_ROOT_LINK | LINUX_PROC_PID_EXE) {
        if linux_flags & 0xc0 == 0xc0 {
            return Some(linux_err(EEXIST));
        }
        if linux_flags & O_NOFOLLOW == 0 {
            if file == LINUX_PROC_PID_EXE {
                // Never create, overwrite or truncate through an exe link.
                if linux_flags & opath::O_PATH == 0 && linux_flags & (3 | 0o100 | 0o1000) != 0 {
                    return Some(linux_err(EACCES));
                }
                #[cfg(target_arch = "x86_64")]
                if let Some(exe) = anonymous_executable(packed) {
                    return Some(open_anonymous_readonly(exe, linux_flags));
                }
                return Some(match executable_path(packed) {
                    Ok(path) => linux_open_linux_path(&path, linux_flags, 0),
                    Err(errno) => linux_err(errno),
                });
            }
            // Return a real directory description of this LXE root. All
            // later *at calls retain the normal mount and rootfs checks.
            return Some(linux_open_linux_path("/", linux_flags, 0));
        }
        if linux_flags & opath::O_PATH == 0 {
            return Some(linux_err(ELOOP));
        }
        if linux_flags & 0o200000 != 0 {
            return Some(linux_err(ENOTDIR));
        }
        return None; // O_PATH | O_NOFOLLOW holds the link itself.
    }
    if linux_flags & O_NOFOLLOW != 0 && (file == LINUX_PROC_PID_FD_ENTRY || dev_fd_link(abs).is_some()) {
        return Some(linux_err(ELOOP));
    }
    if file != LINUX_PROC_PID_FD_ENTRY {
        return None;
    }

    let flags = map_open_flags(linux_flags);
    if linux_flags & 0xc0 == 0xc0 { // O_CREAT | O_EXCL
        return Some(linux_err(EEXIST));
    }

    let (target_pid, target_fd) = unpack_proc_fd(packed);
    if !crate::task::scheduler::linux_owns_fds(target_pid) {
        return Some(linux_err(EACCES));
    }
    let entry = match crate::task::scheduler::thread_fd_get(target_pid, target_fd) {
        Some(entry) if !matches!(entry.kind, crate::fs::fd_table::FdKind::None) => entry,
        _ => return Some(linux_err(ENOENT)),
    };

    // A new description, also for Chromium, which opens shared memory for
    // reading before it passes it to a renderer. A dup would keep the write
    // access and share the position.
    #[cfg(target_arch = "x86_64")]
    if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
        if linux_flags & opath::O_PATH == 0 {
            if let Some(result) = reopen_file(global_id, linux_flags) {
                return Some(result);
            }
        }
    }

    // Shell redirections use O_CREAT and O_TRUNC even for an existing
    // output pipe or terminal. Neither flag changes these endpoints.
    use crate::fs::fd_table::FdKind;
    let output = matches!(entry.kind, FdKind::PipeWrite { .. } | FdKind::PipeReadWrite { .. } | FdKind::PtySlave { .. } | FdKind::Tty);
    if flags & (4 | 8) != 0 && !(output && linux_flags & 3 == 1) {
        return Some(linux_err(EACCES));
    }
    // A data open through an O_PATH handle needs a real, independent
    // description. Duplicating the handle breaks both read and readdir.
    if let FdKind::LinuxPath { id } = entry.kind {
        if linux_flags & opath::O_PATH == 0 {
            if let Some(result) = opath::reopen_fifo(id, linux_flags) { return Some(result); }
        }
        if linux_flags & (opath::O_PATH | 3) == 0 {
            let native = match opath::attached_path(id, linux_flags & 0o200000 != 0) {
                Ok(native) => native,
                Err(errno) => return Some(linux_err(errno)),
            };
            if !linux_path_under_rootfs(&current_linux_rootfs(), &native) {
                return Some(linux_err(EACCES));
            }
            // A followed link was resolved when the handle was opened.
            // Never follow a final symlink held with O_PATH | O_NOFOLLOW.
            let path = linux_strip_rootfs(&native);
            return Some(linux_open_linux_path(&path, linux_flags | O_NOFOLLOW, 0));
        }
    }
    procfd_incref_kind(entry.kind);
    let fd = match crate::task::scheduler::current_fd_alloc(entry.kind) {
        Some(fd) => fd,
        None => {
            procfd_decref_kind(entry.kind);
            return Some(linux_err(EMFILE));
        }
    };
    if (flags & 0x10) != 0 {
        crate::task::scheduler::current_fd_set_cloexec(fd, true);
    }
    if entry.flags.nonblock {
        crate::task::scheduler::current_fd_set_nonblock(fd, true);
    }

    crate::serial_verbose_println!(
        "lxe linux open-proc-fd: ok linux='{}' target_pid={} target_fd={} fd={}",
        abs,
        target_pid,
        target_fd,
        fd
    );
    Some(fd as u64)
}
