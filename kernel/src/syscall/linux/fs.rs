mod slave;
use super::*;
use crate::fs::{permissions::posix, vfs::tmpfs};

pub(super) fn linux_umask(mask: u64) -> u64 {
    use crate::task::scheduler;
    let mut identity = scheduler::current_linux_identity();
    let previous = identity.set_umask(mask as u16);
    scheduler::set_linux_identity(scheduler::current_tid(), identity);
    previous as u64
}

fn creation_mode(mode: u64, directory: bool) -> u16 {
    let mask = crate::task::scheduler::current_linux_identity().umask();
    posix::encode(mode as u16 & !mask, directory)
}

macro_rules! lookup_path {
    ($raw:expr) => {
        match linux_lookup_path($raw) {
            Ok(path) => path,
            Err(errno) => return linux_err(errno),
        }
    }
}

/// A path for a call that follows the last link, of which /proc/PID/cwd has
/// no entry on a volume.
fn follow_cwd(path: String, nofollow: bool) -> String {
    if nofollow { return path; }
    procfs::cwd_target(&path).unwrap_or(path)
}

pub(super) fn linux_open(path_ptr: u64, linux_flags: u64, mode: u64) -> u64 {
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    linux_open_linux_path(raw_path, linux_flags, mode)
}

pub(super) fn linux_openat(dirfd: i32, path_ptr: u64, linux_flags: u64, mode: u64) -> u64 {
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    if dirfd == LINUX_AT_FDCWD || raw_path.starts_with('/') {
        return linux_open_linux_path(raw_path, linux_flags, mode);
    }
    if let Some(result) = procfs::open_detached(dirfd, raw_path, linux_flags) {
        return result;
    }
    if let Some(result) = linux_proc_at_path(dirfd, &raw_path) {
        return match result {
            Ok(abs) if linux_path_under_rootfs("/proc", &abs)
                && !raw_path.split('/').any(|part| part == "..") => {
                // A procfs directory description still refers to its own
                // mount when pivot_root hides /proc in the active tree.
                match procfs::visible_proc_node(&abs) {
                    Some((file, pid)) => linux_open_proc_fd_entry(&abs, file, pid, linux_flags)
                        .unwrap_or_else(|| linux_open_proc_file(&abs, file, pid, linux_flags)),
                    None => linux_err(ENOENT),
                }
            }
            Ok(abs) => linux_open_linux_path(&abs, linux_flags, mode),
            Err(errno) => linux_err(errno),
        };
    }
    let path = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_open_translated(&path, linux_flags, raw_path, mode)
}

pub(super) fn linux_stat(path_ptr: u64, stat_ptr: u64, nofollow: bool) -> u64 {
    if path_ptr == 0
        || stat_ptr == 0
        || !super::handlers::helpers::is_user_range_writable(stat_ptr, stat_size())
    {
        return linux_err(EFAULT);
    }
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    let abs = follow_cwd(lookup_path!(raw_path), nofollow);
    if linux_fb_is_path(&abs) {
        return linux_fb_stat(stat_ptr);
    }
    if let Some((file, pid)) = linux_proc_stat_node(&abs, nofollow) {
        return linux_write_proc_stat(stat_ptr, file, pid);
    }
    let path = linux_translate_path(&abs);
    linux_stat_translated(&path, stat_ptr, nofollow)
}

pub(super) fn linux_newfstatat(dirfd: i32, path_ptr: u64, stat_ptr: u64, flags: u64) -> u64 {
    if stat_ptr == 0 || !super::handlers::helpers::is_user_range_writable(stat_ptr, stat_size()) {
        return linux_err(EFAULT);
    }
    let raw_path = if path_ptr == 0 {
        ""
    } else {
        match super::handlers::helpers::read_user_str_safe(path_ptr) {
            Some(path) => path,
            None => return linux_err(EFAULT),
        }
    };
    if raw_path.is_empty() && (flags & LINUX_AT_EMPTY_PATH) != 0 {
        return linux_fstat(dirfd as u32, stat_ptr);
    }
    if raw_path.starts_with('/') || dirfd == LINUX_AT_FDCWD {
        let abs = follow_cwd(lookup_path!(&raw_path), flags & LINUX_AT_SYMLINK_NOFOLLOW != 0);
        if linux_fb_is_path(&abs) {
            return linux_fb_stat(stat_ptr);
        }
        if let Some((file, pid)) = linux_proc_stat_node(&abs, flags & LINUX_AT_SYMLINK_NOFOLLOW != 0) {
            return linux_write_proc_stat(stat_ptr, file, pid);
        }
        if raw_path.is_empty() {
            return linux_err(ENOENT);
        }
        let path = linux_translate_absolute_path(&abs);
        return linux_stat_translated(&path, stat_ptr, (flags & LINUX_AT_SYMLINK_NOFOLLOW) != 0);
    } else if let Some(result) = linux_proc_at_path(dirfd, &raw_path) {
        match result {
            Ok(abs) => {
                if let Some((file, pid)) = linux_proc_stat_node(&abs, flags & LINUX_AT_SYMLINK_NOFOLLOW != 0) {
                    return linux_write_proc_stat(stat_ptr, file, pid);
                }
                return linux_err(ENOENT);
            }
            Err(errno) => return linux_err(errno),
        }
    }
    let path = match linux_translate_at_raw(dirfd, raw_path) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_stat_translated(&path, stat_ptr, (flags & LINUX_AT_SYMLINK_NOFOLLOW) != 0)
}

pub(super) fn linux_access(path_ptr: u64, mode: u64) -> u64 {
    const ACCESS_MODE_MASK: u64 = 0x7; // R_OK | W_OK | X_OK

    if (mode & !ACCESS_MODE_MASK) != 0 {
        return linux_err(EINVAL);
    }
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    let abs = follow_cwd(lookup_path!(raw_path), false);
    if linux_fb_is_path(&abs) {
        return 0;
    }
    if let Some((file, _)) = linux_proc_node(&abs) {
        return proc_access(&abs, file, mode);
    }
    let path = linux_translate_path(&abs);
    if let Some(ret) = ptmx::access(&path, mode) { return ret; }
    let resolved = match linux_resolve_translated_path(&path, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_access_translated(&resolved, mode, true)
}

fn open_tty(linux_flags: u64) -> u64 {
    if let Some(result) = ptmx::open_controlling(linux_flags) { return result; }
    // Existing TTY descriptors survive setsid, the controlling TTY does not.
    if linux_tty_detached() { return linux_err(6); } // ENXIO
    let pty_id = crate::task::scheduler::current_thread_pty_id();
    let kind = if pty_id != 0 {
        crate::fs::fd_table::FdKind::PtySlave { pty_id }
    } else {
        crate::fs::fd_table::FdKind::Tty
    };
    // Programs open their terminal with O_NONBLOCK to drop what was typed.
    let flags = crate::fs::fd_table::FdFlags {
        cloexec: linux_flags & 0o2000000 != 0,
        nonblock: linux_flags & 0o4000 != 0,
    };
    crate::task::scheduler::current_fd_alloc_flags(kind, flags).map_or(linux_err(EMFILE), u64::from)
}

pub(super) fn linux_open_linux_path(path: &str, linux_flags: u64, mode: u64) -> u64 {
    let abs = follow_cwd(lookup_path!(path), linux_flags & 0o400000 != 0); // O_NOFOLLOW
    if crate::task::confinement::hides(&mounts::pseudo(&abs)) { return linux_err(EACCES); }
    if !devices::may_open(&mounts::pseudo(&abs), linux_flags) { return linux_err(EPERM); }
    if linux_flags & opath::O_PATH != 0 {
        // A sandbox asks /proc for the name of a device it has just bound.
        let device = mounts::pseudo(&abs);
        if device != abs.as_str() && matches!(device.as_ref(), "/dev/null" | "/dev/zero" | "/dev/tty") {
            return opath::open_as(&linux_translate_absolute_path(&abs), linux_flags, Some(abs.clone()))
                .map_or_else(linux_err, u64::from);
        }
    }
    if let Some(result) = ptmx::open(&abs, linux_flags) {
        return result;
    }
    if mounts::pseudo(&abs) == "/dev/tty" {
        return open_tty(linux_flags);
    }
    if linux_fb_is_path(&abs) {
        return linux_fb_open(linux_flags);
    }
    if let Some((proc_file, pid)) = linux_proc_node(&abs) {
        if let Some(ret) = linux_open_proc_fd_entry(&abs, proc_file, pid, linux_flags) {
            return ret;
        }
        return linux_open_proc_file(&abs, proc_file, pid, linux_flags);
    }
    let translated = linux_translate_absolute_path(&abs);
    linux_open_translated(&translated, linux_flags, &abs, mode)
}

pub(super) fn linux_open_translated(path: &str, linux_flags: u64, linux_path: &str, mode: u64) -> u64 {
    if path.contains(devices::MOUNT) {
        if let Some((file, id)) = devices::lookup(&mounts::pseudo(&linux_strip_rootfs(path))) {
            return devices::open(&linux_strip_rootfs(path), file, id, linux_flags);
        }
    }
    const LINUX_O_DIRECTORY: u64 = 0o200000;
    const LINUX_O_EXCL: u64 = 0o200;
    const LINUX_O_NOFOLLOW: u64 = 0o400000;
    const LINUX_O_NONBLOCK: u64 = 0o4000;
    const LINUX_O_TMPFILE: u64 = 0o20000000 | LINUX_O_DIRECTORY;

    if linux_flags & opath::O_PATH != 0 {
        return opath::open(path, linux_flags).map_or_else(linux_err, u64::from);
    }
    if (linux_flags & LINUX_O_TMPFILE) == LINUX_O_TMPFILE {
        return linux_err(EOPNOTSUPP);
    }
    let flags = map_open_flags(linux_flags);
    let accmode = linux_flags & 0x3;
    let cloexec = (flags & 0x10) != 0;
    let nonblock = (linux_flags & LINUX_O_NONBLOCK) != 0;
    let nofollow = (linux_flags & LINUX_O_NOFOLLOW) != 0;
    let excl = (linux_flags & LINUX_O_EXCL) != 0;
    let file_flags = crate::fs::file::FileFlags {
        read: accmode != 1,
        write: accmode == 1 || accmode == 2,
        append: (flags & 2) != 0,
        create: (flags & 4) != 0,
        truncate: (flags & 8) != 0,
        sync: (flags & 0x20) != 0,
    };
    if (file_flags.create || file_flags.truncate) && crate::task::scheduler::current_fd_table_full() {
        return linux_err(EMFILE);
    }
    let resolved_path = match linux_resolve_translated_path(path, !nofollow, file_flags.create) {
        Ok(path) => path,
        Err(errno) => {
            if let Some(node) = (errno == ENOENT && !nofollow).then(|| link_into_proc(path)).flatten() {
                return linux_open_linux_path(&node, linux_flags, mode);
            }
            linux_log_path_error("open-resolve", linux_path, path, path, errno);
            return linux_err(errno);
        }
    };
    // /dev/ptmx can be a link into a terminal file system.
    if resolved_path != path {
        if let Some(result) = ptmx::open(&resolved_path, linux_flags) {
            return result;
        }
        // Creating through a link to /dev/stderr writes there.
        if file_flags.create && linux_proc_node(&linux_strip_rootfs(&resolved_path)).is_some() {
            return linux_open_linux_path(&linux_strip_rootfs(&resolved_path), linux_flags, mode);
        }
    }
    if resolved_path.contains("/dev/") && !devices::may_open(&linux_strip_rootfs(&resolved_path), linux_flags) {
        return linux_err(EPERM);
    }
    let changes = accmode != 0 || file_flags.create || file_flags.truncate;
    if let Err(e) = crate::task::confinement::open(&linux_strip_rootfs(&resolved_path), changes) {
        return linux_fs_err(e);
    }
    if nofollow
        && matches!(
            crate::fs::vfs::lstat(&resolved_path),
            Ok(st) if st.is_symlink
        )
    {
        return linux_err(ELOOP);
    }
    if excl
        && file_flags.create
        && (crate::fs::vfs::stat(&resolved_path).is_ok()
            || crate::fs::vfs::lstat(&resolved_path).is_ok())
    {
        return exists_already(&resolved_path);
    }

    if socket::unix::metadata(&resolved_path).is_some() {
        return linux_err(if excl && file_flags.create { EEXIST } else { 6 }); // ENXIO
    }
    if let Some(result) = fifo::open(&resolved_path, linux_flags) {
        return result;
    }
    if (linux_flags & LINUX_O_DIRECTORY) != 0 || file_flags.write || file_flags.truncate {
        match crate::fs::vfs::stat(&resolved_path) {
            Ok(st) => {
                let is_dir = st.file_type == crate::fs::file::FileType::Directory && !st.is_symlink;
                if (linux_flags & LINUX_O_DIRECTORY) != 0 && !is_dir {
                    return linux_err(ENOTDIR);
                }
                if is_dir && (file_flags.write || file_flags.truncate) {
                    return linux_err(EISDIR);
                }
            }
            Err(crate::fs::vfs::FsError::NotFound) if file_flags.create => {}
            Err(e) => return linux_fs_err(e),
        }
    }

    let created = inotify::active() && file_flags.create
        && matches!(crate::fs::vfs::lstat(&resolved_path), Err(crate::fs::vfs::FsError::NotFound));
    let mode = file_flags.create.then(|| creation_mode(mode, false));
    if let Some(node) = crate::fs::vfs::tmpfs::node(&resolved_path) {
        if node.rdev() == 0x500 {
            let needed = (if file_flags.read { 4 } else { 0 }) | (if file_flags.write { 2 } else { 0 });
            if let Err(e) = node.check(needed) { return linux_err(fs_errno(e)); }
            return open_tty(linux_flags);
        }
    }
    let change = file_flags.create.then(|| NameChange::begin(&[&resolved_path]));
    let opened = crate::fs::vfs::open_posix(&resolved_path, file_flags, mode);
    drop(change);
    let global_id = match opened {
        Ok(id) => id,
        Err(e) => {
            let errno = fs_errno(e);
            linux_log_path_error("open", linux_path, path, &resolved_path, errno);
            return linux_err(errno);
        }
    };
    if file_flags.create {
        linux_resolve_cache_invalidate_path(&resolved_path);
    }
    let Some(local_fd) = crate::task::scheduler::current_fd_alloc_flags(
        crate::fs::fd_table::FdKind::File { global_id },
        crate::fs::fd_table::FdFlags { cloexec, nonblock },
    ) else {
        crate::fs::vfs::decref(global_id);
        return linux_err(EMFILE);
    };
    if created {
        inotify::notify(&resolved_path, inotify::CREATE);
    }
    inotify::notify(&resolved_path, inotify::OPEN);
    if file_flags.truncate {
        inotify::notify(&resolved_path, inotify::MODIFY);
    }
    trace::trace_open(linux_path, &resolved_path, local_fd, global_id, linux_flags);
    linux_log_library_open(linux_path, &resolved_path, local_fd, global_id);
    local_fd as u64
}

pub(super) fn linux_visible_mode(anyos_type: u32, mode: u32) -> u32 {
    if let Some(bits) = posix::decode(mode as u16) {
        let sticky = anyos_type == 1 && (mode as u16 & tmpfs::STICKY != 0);
        return bits as u32 | if sticky { 0o1000 } else { 0 };
    }
    if mode == 0 || mode == 0xFFF {
        return match anyos_type {
            1 => 0o755,
            2 => 0o666,
            3 => 0o777,
            4 | 5 => 0o666,
            _ => 0o644,
        };
    }
    if anyos_type == 3 {
        return 0o777;
    }
    posix::native_bits(mode as u16, anyos_type == 1) as u32
}

pub(super) fn linux_fsync(fd: u32) -> u64 {
    linux_sync_fd(fd, true)
}

pub(super) fn linux_fdatasync(fd: u32) -> u64 {
    linux_sync_fd(fd, false)
}

pub(super) fn linux_sync() -> u64 {
    crate::fs::vfs::sync_all();
    0
}

pub(super) fn linux_syncfs(fd: u32) -> u64 {
    if crate::task::scheduler::current_fd_get(fd).is_none() {
        return linux_err(EBADF);
    }
    crate::fs::vfs::sync_all();
    0
}

pub(super) fn linux_sync_file_range(fd: u32, _offset: u64, _nbytes: u64, _flags: u64) -> u64 {
    if crate::task::scheduler::current_fd_get(fd).is_none() {
        return linux_err(EBADF);
    }
    // Linux allows this as a range writeback hint. Our block cache is sector
    // keyed and the VFS currently lacks a range-only flush API, so treat this
    // as a successful scheduling hint instead of forcing a global disk flush.
    0
}

fn linux_sync_fd(fd: u32, flush_hardware: bool) -> u64 {
    use crate::fs::fd_table::FdKind;

    match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => match entry.kind {
            FdKind::File { global_id } => {
                let result = if flush_hardware {
                    crate::fs::vfs::fsync(global_id)
                } else {
                    crate::fs::vfs::fdatasync(global_id)
                };
                let ret = match result {
                    Ok(()) => 0,
                    Err(e) => linux_fs_err(e),
                };
                trace::trace_fsync(
                    if flush_hardware { "fsync" } else { "fdatasync" },
                    fd,
                    global_id,
                    ret,
                );
                ret
            }
            FdKind::PipeRead { .. }
            | FdKind::PipeWrite { .. }
            | FdKind::PipeReadWrite { .. }
            | FdKind::Tty
            | FdKind::UnixPty { .. }
            | FdKind::PtySlave { .. }
            | FdKind::LinuxEvent { .. }
            | FdKind::LinuxSocket { .. }
            | FdKind::LinuxProc { .. }
            | FdKind::LinuxFramebuffer { .. } => 0,
            FdKind::None | FdKind::LinuxPath { .. } => linux_err(EBADF),
        },
        None => linux_err(EBADF),
    }
}

pub(super) fn linux_log_library_open(
    linux_path: &str,
    resolved_path: &str,
    fd: u32,
    global_id: u32,
) {
    if !super::trace::enabled() || (!linux_path.contains(".so") && !resolved_path.contains(".so")) {
        return;
    }
    match crate::fs::vfs::fstat(global_id) {
        Ok((_file_type, size, _position, _mtime)) => {
            let (dev, ino) = linux_fd_identity(global_id);
            crate::serial_verbose_println!(
                "lxe linux open-resolve: ok linux='{}' resolved='{}' fd={} size={} dev={} ino={}",
                linux_path,
                resolved_path,
                fd,
                size,
                dev,
                ino
            );
        }
        Err(_) => {
            crate::serial_verbose_println!(
                "lxe linux open-resolve: ok linux='{}' resolved='{}' fd={}",
                linux_path,
                resolved_path,
                fd
            );
        }
    }
}

/// Native device files carry no number. Report the one Linux programs
/// compare, for example to check that /dev/null has not been replaced.
fn put_device_number(ptr: u64, extended: bool, path: &str) {
    let (major, minor) = match path {
        "/dev/null" => (1u32, 3u32),
        "/dev/zero" => (1, 5),
        "/dev/console" => (5, 1),
        _ => return,
    };
    // Callers verify the complete stat64 or statx output buffer first.
    unsafe {
        if extended {
            write_u32(ptr, 128, major);
            write_u32(ptr, 132, minor);
        } else {
            write_u64(ptr, if compat32() { 32 } else { 40 }, (major << 8 | minor) as u64);
        }
    }
}

/// Preserve both the tmpfs inode and its character device number, including
/// when stat is requested through an open or O_PATH descriptor after unlink.
pub(super) fn tmpfs_stat(node: &crate::fs::vfs::tmpfs::Node, ptr: u64, extended: bool) -> bool {
    let rdev = node.rdev();
    let st = node.stat();
    if rdev == 0 && (st.file_type != crate::fs::file::FileType::Regular || st.is_symlink) {
        return false;
    }
    let (dev, ino) = node.identity();
    let write = if extended { write_linux_statx } else { write_linux_stat };
    let kind = if rdev == 0 { 0 } else { 2 };
    write(ptr, dev, ino, kind, st.size, st.uid as u32, st.gid as u32,
        linux_visible_mode(kind, st.mode as u32), st.times);
    // Callers verify the complete stat64 or statx output buffer first.
    unsafe {
        if rdev == 0 {
            let links = node.links();
            if extended {
                write_u32(ptr, 16, links);
            } else if compat32() {
                write_u32(ptr, 20, links);
            } else {
                write_u64(ptr, 16, links as u64);
            }
        } else if extended {
            write_u32(ptr, 128, rdev >> 8);
            write_u32(ptr, 132, rdev & 255);
        } else {
            write_u64(ptr, if compat32() { 32 } else { 40 }, rdev as u64);
        }
    }
    true
}

pub(super) fn linux_stat_translated(path: &str, stat_ptr: u64, nofollow: bool) -> u64 {
    if let Some(ret) = ptmx::stat_path(path, stat_ptr, false) { return ret; }
    let path = match linux_resolve_translated_path(path, !nofollow, false) {
        Ok(path) => path,
        Err(errno) => {
            if let Some(node) = (errno == ENOENT && !nofollow).then(|| link_into_proc(path)).flatten() {
                if let Some((file, pid)) = linux_proc_stat_node(&node, false) {
                    return linux_write_proc_stat(stat_ptr, file, pid);
                }
            }
            return linux_err(errno);
        }
    };
    if let Some((ino, uid, gid, mode)) = socket::unix::metadata(&path) {
        write_linux_stat(stat_ptr, 0, ino as u64, 5, 0, uid, gid, mode, 0);
        return 0;
    }
    if let Some(info) = fifo::metadata(&path) {
        fifo::stat(info, stat_ptr, false);
        return 0;
    }
    let ret = if nofollow {
        crate::fs::vfs::lstat(&path)
    } else {
        crate::fs::vfs::stat(&path)
    };
    match ret {
        Ok(st) => {
            let type_val = if st.is_symlink {
                3
            } else {
                match st.file_type {
                    crate::fs::file::FileType::Directory => 1,
                    crate::fs::file::FileType::Device => 2,
                    _ => 0,
                }
            };
            let uid = visible_owner(st.uid);
            if matches!(type_val, 0 | 2) && crate::fs::vfs::tmpfs::node(&path)
                .is_some_and(|node| tmpfs_stat(&node, stat_ptr, false)) { return 0; }
            let (dev, ino) = linux_stat_identity(&path);
            write_linux_stat(
                stat_ptr,
                dev,
                ino,
                type_val,
                st.size as u64,
                uid,
                st.gid as u32,
                linux_visible_mode(type_val, st.mode as u32),
                st.times,
            );
            if let Some((_, names)) = crate::fs::vfs::links::info(&path) {
                write_link_count(stat_ptr, names, false);
            }
            put_device_number(stat_ptr, false, &path);
            0
        }
        Err(crate::fs::vfs::FsError::NotFound) => linux_err(ENOENT),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_fstat(fd: u32, stat_ptr: u64) -> u64 {
    if stat_ptr == 0 || !super::handlers::helpers::is_user_range_writable(stat_ptr, stat_size()) {
        return linux_err(EFAULT);
    }

    use crate::fs::fd_table::FdKind;
    match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => match entry.kind {
            FdKind::File { global_id } => match crate::fs::vfs::fstat_with_metadata(global_id) {
                Ok((file_type, size, _position, times, mode)) => {
                    if crate::fs::vfs::tmpfs::get(global_id)
                        .is_some_and(|file| tmpfs_stat(&file.node, stat_ptr, false)) { return 0; }
                    let (dev, ino) = linux_fd_identity(global_id);
                    let times = linux_fd_metadata_times(global_id).unwrap_or(times);
                    let (uid, gid) = descriptor_owner(global_id);
                    write_linux_stat(
                        stat_ptr,
                        dev,
                        ino,
                        anyos_file_type(file_type),
                        size as u64,
                        uid,
                        gid,
                        linux_visible_mode(anyos_file_type(file_type), mode as u32),
                        times,
                    );
                    if let Some(names) = crate::fs::vfs::links::fd_names(global_id) {
                        write_link_count(stat_ptr, names, false);
                    }
                    if anyos_file_type(file_type) == 2 {
                        if let Ok(path) = crate::fs::vfs::get_fd_path(global_id) {
                            put_device_number(stat_ptr, false, &path);
                        }
                    }
                    0
                }
                Err(_) => linux_err(EBADF),
            },
            FdKind::PipeRead { pipe_id } | FdKind::PipeWrite { pipe_id } | FdKind::PipeReadWrite { pipe_id } => {
                if let Some(info) = crate::ipc::anon_pipe::fifo_info(pipe_id) {
                    fifo::stat(info, stat_ptr, false);
                } else {
                    write_linux_stat(stat_ptr, 0, 2, 4, 0, 0, 0, 0o666, 0);
                }
                0
            }
            FdKind::UnixPty { end } => ptmx::stat(end.master, end.id, stat_ptr, false),
            FdKind::PtySlave { pty_id } if crate::ipc::pty::has_window(pty_id) => ptmx::stat_window(pty_id, stat_ptr, false),
            FdKind::Tty | FdKind::PtySlave { .. } => {
                // The same file as /dev/tty, so that ttyname() finds its name.
                if linux_fd_is_tty(fd) {
                    let path = linux_translate_absolute_path("/dev/tty");
                    if linux_stat_translated(&path, stat_ptr, false) == 0 {
                        return 0;
                    }
                }
                // Plain byte streams are pipes, see linux_fd_is_tty.
                let kind = if linux_fd_is_tty(fd) { 2 } else { 4 };
                write_linux_stat(stat_ptr, 0, 2, kind, 0, 0, 0, 0o666, 0);
                0
            }
            FdKind::LinuxEvent { id } => {
                write_linux_stat(stat_ptr, 0, id as u64, 0, 0, 0, 0, 0o600, 0);
                0
            }
            FdKind::LinuxSocket { socket_id } => {
                socket::inode(socket_id).map_or_else(|| linux_err(EBADF), |ino| socket_stat(stat_ptr, ino, false))
            }
            FdKind::LinuxPath { id } => opath::stat(id, stat_ptr, false),
            FdKind::LinuxProc { file, pid, .. } => linux_write_proc_stat(stat_ptr, file, pid),
            FdKind::LinuxFramebuffer { .. } => linux_fb_stat(stat_ptr),
            FdKind::None => linux_err(EBADF),
        },
        None => linux_err(EBADF),
    }
}

pub(super) fn linux_statx(
    dirfd: i32,
    path_ptr: u64,
    flags: u64,
    _mask: u64,
    statx_ptr: u64,
) -> u64 {
    const AT_NO_AUTOMOUNT: u64 = 0x800;
    const AT_STATX_SYNC_TYPE: u64 = 0x6000;
    const ALLOWED_FLAGS: u64 =
        LINUX_AT_SYMLINK_NOFOLLOW | LINUX_AT_EMPTY_PATH | AT_NO_AUTOMOUNT | AT_STATX_SYNC_TYPE;

    if statx_ptr == 0 || !super::handlers::helpers::is_user_range_accessible(statx_ptr, 256) {
        return linux_err(EFAULT);
    }
    if (flags & !ALLOWED_FLAGS) != 0 {
        return linux_err(EINVAL);
    }

    let raw_path = if path_ptr == 0 {
        ""
    } else {
        match super::handlers::helpers::read_user_str_safe(path_ptr) {
            Some(path) => path,
            None => return linux_err(EFAULT),
        }
    };

    if raw_path.is_empty() {
        if (flags & LINUX_AT_EMPTY_PATH) == 0 {
            return linux_err(ENOENT);
        }
        if dirfd == LINUX_AT_FDCWD {
            return linux_err(ENOENT);
        }
        return linux_fstatx(dirfd as u32, statx_ptr);
    }

    if raw_path.starts_with('/') || dirfd == LINUX_AT_FDCWD {
        let abs = follow_cwd(lookup_path!(&raw_path), flags & LINUX_AT_SYMLINK_NOFOLLOW != 0);
        if linux_fb_is_path(&abs) {
            return linux_fb_statx(statx_ptr);
        }
        if let Some((file, pid)) = linux_proc_stat_node(&abs, flags & LINUX_AT_SYMLINK_NOFOLLOW != 0) {
            return linux_write_proc_statx(statx_ptr, file, pid);
        }
        let path = linux_translate_absolute_path(&abs);
        return linux_statx_translated(&path, statx_ptr, (flags & LINUX_AT_SYMLINK_NOFOLLOW) != 0);
    } else if let Some(result) = linux_proc_at_path(dirfd, &raw_path) {
        match result {
            Ok(abs) => {
                if let Some((file, pid)) = linux_proc_stat_node(&abs, flags & LINUX_AT_SYMLINK_NOFOLLOW != 0) {
                    return linux_write_proc_statx(statx_ptr, file, pid);
                }
                return linux_err(ENOENT);
            }
            Err(errno) => return linux_err(errno),
        }
    }

    let path = match linux_translate_at_raw(dirfd, raw_path) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_statx_translated(&path, statx_ptr, (flags & LINUX_AT_SYMLINK_NOFOLLOW) != 0)
}

pub(super) fn linux_fstatx(fd: u32, statx_ptr: u64) -> u64 {
    use crate::fs::fd_table::FdKind;
    match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => match entry.kind {
            FdKind::File { global_id } => match crate::fs::vfs::fstat_with_metadata(global_id) {
                Ok((file_type, size, _position, times, mode)) => {
                    if crate::fs::vfs::tmpfs::get(global_id)
                        .is_some_and(|file| tmpfs_stat(&file.node, statx_ptr, true)) { return 0; }
                    let (dev, ino) = linux_fd_identity(global_id);
                    let times = linux_fd_metadata_times(global_id).unwrap_or(times);
                    let (uid, gid) = descriptor_owner(global_id);
                    write_linux_statx(
                        statx_ptr,
                        dev,
                        ino,
                        anyos_file_type(file_type),
                        size as u64,
                        uid,
                        gid,
                        linux_visible_mode(anyos_file_type(file_type), mode as u32),
                        times,
                    );
                    if let Some(names) = crate::fs::vfs::links::fd_names(global_id) {
                        write_link_count(statx_ptr, names, true);
                    }
                    if anyos_file_type(file_type) == 2 {
                        if let Ok(path) = crate::fs::vfs::get_fd_path(global_id) {
                            put_device_number(statx_ptr, true, &path);
                        }
                    }
                    0
                }
                Err(_) => linux_err(EBADF),
            },
            FdKind::PipeRead { pipe_id } | FdKind::PipeWrite { pipe_id } | FdKind::PipeReadWrite { pipe_id } => {
                if let Some(info) = crate::ipc::anon_pipe::fifo_info(pipe_id) {
                    fifo::stat(info, statx_ptr, true);
                } else {
                    write_linux_statx(statx_ptr, 0, 2, 4, 0, 0, 0, 0o666, 0);
                }
                0
            }
            FdKind::UnixPty { end } => ptmx::stat(end.master, end.id, statx_ptr, true),
            FdKind::PtySlave { pty_id } if crate::ipc::pty::has_window(pty_id) => ptmx::stat_window(pty_id, statx_ptr, true),
            FdKind::Tty | FdKind::PtySlave { .. } => {
                // The same file as /dev/tty, so that ttyname() finds its name.
                if linux_fd_is_tty(fd) {
                    let path = linux_translate_absolute_path("/dev/tty");
                    if linux_statx_translated(&path, statx_ptr, false) == 0 {
                        return 0;
                    }
                }
                // Plain byte streams are pipes, see linux_fd_is_tty.
                let kind = if linux_fd_is_tty(fd) { 2 } else { 4 };
                write_linux_statx(statx_ptr, 0, 2, kind, 0, 0, 0, 0o666, 0);
                0
            }
            FdKind::LinuxEvent { id } => {
                write_linux_statx(statx_ptr, 0, id as u64, 0, 0, 0, 0, 0o600, 0);
                0
            }
            FdKind::LinuxSocket { socket_id } => {
                socket::inode(socket_id).map_or_else(|| linux_err(EBADF), |ino| socket_stat(statx_ptr, ino, true))
            }
            FdKind::LinuxPath { id } => opath::stat(id, statx_ptr, true),
            FdKind::LinuxProc { file, pid, .. } => linux_write_proc_statx(statx_ptr, file, pid),
            FdKind::LinuxFramebuffer { .. } => linux_fb_statx(statx_ptr),
            FdKind::None => linux_err(EBADF),
        },
        None => linux_err(EBADF),
    }
}

pub(super) fn linux_statx_translated(path: &str, statx_ptr: u64, nofollow: bool) -> u64 {
    if let Some(ret) = ptmx::stat_path(path, statx_ptr, true) { return ret; }
    let path = match linux_resolve_translated_path(path, !nofollow, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if let Some((ino, uid, gid, mode)) = socket::unix::metadata(&path) {
        write_linux_statx(statx_ptr, 0, ino as u64, 5, 0, uid, gid, mode, 0);
        return 0;
    }
    if let Some(info) = fifo::metadata(&path) {
        fifo::stat(info, statx_ptr, true);
        return 0;
    }
    let ret = if nofollow {
        crate::fs::vfs::lstat(&path)
    } else {
        crate::fs::vfs::stat(&path)
    };
    match ret {
        Ok(st) => {
            let type_val = if st.is_symlink {
                3
            } else {
                match st.file_type {
                    crate::fs::file::FileType::Directory => 1,
                    crate::fs::file::FileType::Device => 2,
                    _ => 0,
                }
            };
            let uid = visible_owner(st.uid);
            if matches!(type_val, 0 | 2) && crate::fs::vfs::tmpfs::node(&path)
                .is_some_and(|node| tmpfs_stat(&node, statx_ptr, true)) { return 0; }
            let (dev, ino) = linux_stat_identity(&path);
            write_linux_statx(
                statx_ptr,
                dev,
                ino,
                type_val,
                st.size as u64,
                uid,
                st.gid as u32,
                linux_visible_mode(type_val, st.mode as u32),
                st.times,
            );
            if let Some((_, names)) = crate::fs::vfs::links::info(&path) {
                write_link_count(statx_ptr, names, true);
            }
            put_device_number(statx_ptr, true, &path);
            0
        }
        Err(crate::fs::vfs::FsError::NotFound) => linux_err(ENOENT),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_getcwd(buf_ptr: u64, buf_size: u64) -> u64 {
    if buf_ptr == 0 || buf_size == 0 || buf_size > u32::MAX as u64 {
        return linux_err(EFAULT);
    }
    if mounts::current().is_some() && linux_absolute_path(".").starts_with(mounts::STACK) {
        return linux_err(ENOENT);
    }
    match handlers::sys_getcwd(buf_ptr, buf_size as u32) {
        u32::MAX => linux_err(EINVAL),
        error if (error as i32) < 0 => linux_err(-(error as i32)),
        len => len as u64 + 1,
    }
}

pub(super) fn linux_chdir(path_ptr: u64) -> u64 {
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    let linux_path = follow_cwd(lookup_path!(raw_path), false);
    if let Some(entered) = procfs::enter_directory(&linux_path) {
        return entered;
    }
    let host_path = if linux_proc_file_id(&linux_path) == Some(LINUX_PROC_PID_ROOT_LINK) {
        current_linux_rootfs()
    } else {
        linux_translate_path(&linux_path)
    };
    let resolved = match linux_resolve_translated_path(&host_path, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    match crate::fs::vfs::enter_folder(&resolved) {
        Ok(()) => mounts::set_cwd(&linux_strip_rootfs(&resolved)),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_fchdir(fd: u32) -> u64 {
    let name = match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
        Some(crate::fs::fd_table::FdKind::LinuxPath { id }) => opath::directory(id),
        Some(crate::fs::fd_table::FdKind::LinuxProc { file, pid, .. }) => {
            return linux_proc_fd_path(file, pid)
                .and_then(|path| procfs::enter_directory(&path))
                .unwrap_or(linux_err(ENOTDIR));
        }
        _ => linux_fd_path(fd),
    };
    let path = match name {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if path.ends_with(mounts::STACK) && path.strip_suffix(mounts::STACK) == Some(&current_linux_rootfs()) {
        return mounts::set_cwd(mounts::STACK);
    }
    let resolved = match linux_resolve_translated_path(&path, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    match crate::fs::vfs::enter_folder(&resolved) {
        Ok(()) => mounts::set_cwd(&linux_strip_rootfs(&resolved)),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn socket_stat(ptr: u64, ino: u64, statx: bool) -> u64 {
    let Some(mode) = socket::inode_mode(ino) else { return linux_err(EBADF) };
    let uid = crate::task::scheduler::current_thread_linux_ids(true).3 as u32;
    let gid = crate::task::scheduler::current_thread_linux_ids(false).3 as u32;
    if statx {
        write_linux_statx(ptr, 0, ino, 5, 0, uid, gid, mode, 0);
    } else {
        write_linux_stat(ptr, 0, ino, 5, 0, uid, gid, mode, 0);
    }
    0
}

pub(super) fn linux_readlink(path_ptr: u64, buf_ptr: u64, buf_size: u64) -> u64 {
    if buf_ptr == 0 || buf_size == 0 {
        return linux_err(EFAULT);
    }
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    let abs = lookup_path!(raw_path);
    if let Some(result) = linux_proc_readlink(&abs) {
        return match result {
            Ok(target) => linux_copy_readlink_target(&target, buf_ptr, buf_size),
            Err(errno) => linux_err(errno),
        };
    }
    let path = linux_translate_absolute_path(&abs);
    linux_readlink_translated(path, buf_ptr, buf_size)
}

pub(super) fn linux_readlinkat(dirfd: i32, path_ptr: u64, buf_ptr: u64, buf_size: u64) -> u64 {
    if buf_ptr == 0 || buf_size == 0 {
        return linux_err(EFAULT);
    }
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        if matches!(crate::task::scheduler::current_fd_get(dirfd as u32).map(|e| e.kind),
            Some(crate::fs::fd_table::FdKind::LinuxProc { file: LINUX_PROC_PID_ROOT_LINK, .. }))
        {
            return linux_copy_readlink_target("/", buf_ptr, buf_size);
        }
        return opath::readlink(dirfd as u32, buf_ptr, buf_size);
    }
    if raw_path.starts_with('/') || dirfd == LINUX_AT_FDCWD {
        let abs = lookup_path!(&raw_path);
        if let Some(result) = linux_proc_readlink(&abs) {
            return match result {
                Ok(target) => linux_copy_readlink_target(&target, buf_ptr, buf_size),
                Err(errno) => linux_err(errno),
            };
        }
    } else if let Some(result) = linux_proc_at_path(dirfd, &raw_path) {
        return match result {
            Ok(abs) => match linux_proc_readlink(&abs) {
                Some(Ok(target)) => linux_copy_readlink_target(&target, buf_ptr, buf_size),
                Some(Err(errno)) => linux_err(errno),
                None => linux_err(ENOENT),
            },
            Err(errno) => linux_err(errno),
        };
    }
    let path = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_readlink_translated(path, buf_ptr, buf_size)
}

fn linux_readlink_translated(path: String, buf_ptr: u64, buf_size: u64) -> u64 {
    if buf_ptr == 0 || buf_size == 0 {
        return linux_err(EFAULT);
    }
    // realpath() asks this for every part of a path.
    if ptmx::access(&path, 0) == Some(0) { return linux_err(EINVAL); }
    // A case-insensitive lookup can succeed on a different link.
    // Select the directory entry before reading its target.
    let path = match namespace_entry(path) {
        Ok(entry) => entry,
        Err(errno) => return linux_err(errno),
    };
    if socket::unix::metadata(&path).is_some() || fifo::metadata(&path).is_some() {
        return linux_err(EINVAL);
    }
    let mut result = crate::fs::vfs::readlink(&path);
    if matches!(result, Err(crate::fs::vfs::FsError::NotADirectory)) {
        // Volumes in memory do not follow links on the way themselves.
        if let Ok(direct) = linux_resolve_translated_path(&path, false, true) {
            result = crate::fs::vfs::readlink(&direct);
        }
    }
    match result {
        Ok(target) => linux_copy_readlink_target(&linux_strip_rootfs(&target), buf_ptr, buf_size),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_copy_readlink_target(target: &str, buf_ptr: u64, buf_size: u64) -> u64 {
    let bytes = target.as_bytes();
    let to_copy = bytes.len().min(buf_size as usize);
    if !super::handlers::helpers::copy_to_user_bytes(buf_ptr, &bytes[..to_copy], to_copy) {
        return linux_err(EFAULT);
    }
    to_copy as u64
}

pub(super) fn linux_rename(old_ptr: u64, new_ptr: u64) -> u64 {
    linux_renameat_impl(LINUX_AT_FDCWD, old_ptr, LINUX_AT_FDCWD, new_ptr, 0)
}

/// Follow ancestors in the Linux namespace before selecting a mount for
/// a directory-entry operation. Never follow the final entry itself.
fn namespace_entry(path: String) -> Result<String, i32> {
    if mounts::current().is_some() || user_folders::in_home(&path) {
        return linux_resolve_translated_path(&path, false, true);
    }
    let root = current_linux_rootfs();
    let Some(cases) = case_names::of(&root) else { return Ok(path) };
    let Some((parent, name)) = path.rsplit_once('/') else { return Ok(path) };
    if !linux_path_under_rootfs(&root, parent) {
        return Ok(path);
    }
    let mut entry = linux_resolve_translated_path(parent, true, false)?;
    entry.push('/');
    cases.push(&root, &mut entry, name);
    Ok(entry)
}

pub(super) fn linux_renameat(old_dirfd: i32, old_ptr: u64, new_dirfd: i32, new_ptr: u64) -> u64 {
    linux_renameat_impl(old_dirfd, old_ptr, new_dirfd, new_ptr, 0)
}

pub(super) fn linux_renameat2(
    old_dirfd: i32,
    old_ptr: u64,
    new_dirfd: i32,
    new_ptr: u64,
    flags: u64,
) -> u64 {
    const RENAME_NOREPLACE: u64 = 1;
    const RENAME_EXCHANGE: u64 = 2;
    const RENAME_WHITEOUT: u64 = 4;

    if (flags & (RENAME_EXCHANGE | RENAME_WHITEOUT)) != 0 {
        return linux_err(EINVAL);
    }
    if (flags & !RENAME_NOREPLACE) != 0 {
        return linux_err(EINVAL);
    }
    linux_renameat_impl(old_dirfd, old_ptr, new_dirfd, new_ptr, flags)
}

/// "Ab" and "ab" of one file, on a volume that folds case. The new name is
/// free then: `mv Ab ab` would otherwise take it for a folder to move into.
fn only_case_differs(old: &str, new: &str) -> bool {
    old != new && old.eq_ignore_ascii_case(new) && crate::fs::vfs::folds_case(old)
}

fn linux_renameat_impl(
    old_dirfd: i32,
    old_ptr: u64,
    new_dirfd: i32,
    new_ptr: u64,
    flags: u64,
) -> u64 {
    const RENAME_NOREPLACE: u64 = 1;

    let old_path = match linux_translate_at_path(old_dirfd, old_ptr).and_then(namespace_entry) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let new_path = match linux_translate_at_path(new_dirfd, new_ptr).and_then(namespace_entry) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if let Err(error) = confined_change(&[&old_path, &new_path]) { return error; }
    if mounts::crosses_mount(&old_path, &new_path) || tmpfs::different_volumes(&old_path, &new_path) { return linux_err(18); } // EXDEV
    if mounts::busy(&old_path) || mounts::busy(&new_path) {
        return linux_err(EBUSY);
    }
    if let Some(result) = socket::unix::rename(&old_path, &new_path, flags & RENAME_NOREPLACE != 0) {
        return result;
    }
    let change = match fifo::prepare_move(&old_path, &new_path) {
        Ok(change) => change,
        Err(errno) => return linux_err(errno),
    };
    if (flags & RENAME_NOREPLACE) != 0
        && (crate::fs::vfs::stat(&new_path).is_ok() || crate::fs::vfs::lstat(&new_path).is_ok())
        && !only_case_differs(&old_path, &new_path)
    {
        return exists_already(&new_path);
    }
    let _names = NameChange::begin(&[&old_path, &new_path]);
    let replaced = opath::Leaving::before(&new_path);
    #[cfg(target_arch = "x86_64")]
    let renamed = crate::fs::vfs::shm::rename(&old_path, &new_path);
    #[cfg(not(target_arch = "x86_64"))]
    let renamed = crate::fs::vfs::rename(&old_path, &new_path);
    let ret = match renamed {
        Ok(()) => {
            change.commit();
            socket::unix::covered(&new_path);
            socket::unix::moved_folder(&old_path, &new_path);
            linux_resolve_cache_invalidate_path(&old_path);
            linux_resolve_cache_invalidate_path(&new_path);
            replaced.keep();
            opath::moved(&old_path, Some(&new_path));
            inotify::rename(&old_path, &new_path);
            0
        }
        // mv and package managers copy the file after EXDEV.
        Err(crate::fs::vfs::FsError::NotSupported) => linux_err(18),
        Err(e) => linux_fs_err(e),
    };
    trace::trace_path_op("renameat", &old_path, Some(&new_path), ret);
    ret
}

pub(super) fn linux_link(old_ptr: u64, new_ptr: u64) -> u64 {
    let old_path = match linux_translate_user_path(old_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let new_path = match linux_translate_user_path(new_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    // Like linkat without flags: a symbolic link itself gets the second name.
    linux_link_translated(&old_path, &new_path, true)
}

pub(super) fn linux_linkat(
    old_dirfd: i32,
    old_ptr: u64,
    new_dirfd: i32,
    new_ptr: u64,
    flags: u64,
) -> u64 {
    const AT_SYMLINK_FOLLOW: u64 = 0x400;
    if (flags & !AT_SYMLINK_FOLLOW) != 0 {
        return linux_err(EINVAL);
    }
    let old_path = match linux_translate_at_path(old_dirfd, old_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let new_path = match linux_translate_at_path(new_dirfd, new_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_link_translated(&old_path, &new_path, (flags & AT_SYMLINK_FOLLOW) == 0)
}

fn linux_link_translated(old_path: &str, new_path: &str, nofollow: bool) -> u64 {
    let result = link_file(old_path, new_path, nofollow);
    if result == 0 && inotify::active() {
        if let Ok(path) = linux_resolve_translated_path(new_path, false, true) {
            inotify::notify(&path, inotify::CREATE);
        }
    }
    result
}

fn link_file(old_path: &str, new_path: &str, nofollow: bool) -> u64 {
    let old_resolved = match linux_resolve_translated_path(old_path, !nofollow, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let new_resolved = match linux_resolve_translated_path(new_path, false, true) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if mounts::crosses_mount(&old_resolved, &new_resolved) || tmpfs::different_volumes(&old_resolved, &new_resolved) { return linux_err(18); }
    let _names = NameChange::begin(&[new_path, &new_resolved]);
    // A copy would break inode identity and charge the mount twice.
    if let Some((volume, _)) = tmpfs::volume(&old_resolved) {
        return match volume.link_file(&old_resolved, &new_resolved) {
            Ok(()) => {
                linux_resolve_cache_invalidate_path(&new_resolved);
                0
            }
            Err(e) => linux_fs_err(e),
        };
    }
    if crate::fs::vfs::stat(&new_resolved).is_ok() || crate::fs::vfs::lstat(&new_resolved).is_ok() {
        return exists_already(&new_resolved);
    }

    let st = match if nofollow {
        crate::fs::vfs::lstat(&old_resolved)
    } else {
        crate::fs::vfs::stat(&old_resolved)
    } {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    if st.file_type == crate::fs::file::FileType::Directory {
        return linux_err(EPERM);
    }
    if st.is_symlink {
        let target = match crate::fs::vfs::readlink(&old_resolved) {
            Ok(target) => target,
            Err(e) => return linux_fs_err(e),
        };
        return match crate::fs::vfs::create_symlink(&new_resolved, &target) {
            Ok(()) => {
                linux_resolve_cache_invalidate_path(&new_resolved);
                0
            }
            Err(e) => linux_fs_err(e),
        };
    }

    match crate::fs::vfs::links::create(&old_resolved, &new_resolved) {
        Ok(()) => {
            linux_resolve_cache_invalidate_path(&new_resolved);
            return 0;
        }
        // Different protection or a volume without links: keep the copy.
        Err(crate::fs::vfs::FsError::NotSupported) => {}
        Err(e) => return linux_fs_err(e),
    }
    let result = linux_copy_regular_file(&old_resolved, &new_resolved, st.mode, st.uid, st.gid);
    if result == 0 {
        linux_resolve_cache_invalidate_path(&new_resolved);
    }
    result
}

fn linux_copy_regular_file(old_path: &str, new_path: &str, mode: u16, uid: u16, gid: u16) -> u64 {
    let read_flags = crate::fs::file::FileFlags {
        read: true,
        write: false,
        append: false,
        create: false,
        truncate: false,
        sync: false,
    };
    let write_flags = crate::fs::file::FileFlags {
        read: false,
        write: true,
        append: false,
        create: true,
        truncate: true,
        sync: false,
    };
    let src = match crate::fs::vfs::open_posix(old_path, read_flags, None) {
        Ok(fd) => fd,
        Err(e) => return linux_fs_err(e),
    };
    let dst = match crate::fs::vfs::open_posix(new_path, write_flags, None) {
        Ok(fd) => fd,
        Err(e) => {
            let _ = crate::fs::vfs::close(src);
            return linux_fs_err(e);
        }
    };

    let mut buf = [0u8; 4096];
    let mut result = 0;
    loop {
        let n = match crate::fs::vfs::read(src, &mut buf) {
            Ok(n) => n,
            Err(e) => {
                result = linux_fs_err(e);
                break;
            }
        };
        if n == 0 {
            break;
        }
        match crate::fs::vfs::write(dst, &buf[..n]) {
            Ok(written) if written == n => {}
            Ok(_) => {
                result = linux_err(EIO);
                break;
            }
            Err(e) => {
                result = linux_fs_err(e);
                break;
            }
        }
    }
    let _ = crate::fs::vfs::close(src);
    let _ = crate::fs::vfs::close(dst);
    if result == 0 {
        let _ = crate::fs::vfs::set_mode(new_path, mode);
        let _ = crate::fs::vfs::set_owner(new_path, uid, gid);
    } else {
        let _ = crate::fs::vfs::delete(new_path);
    }
    result
}

pub(super) fn linux_symlink(target_ptr: u64, link_path_ptr: u64) -> u64 {
    let link_path = match linux_translate_user_path(link_path_ptr).and_then(namespace_entry) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_symlink_translated(target_ptr, &link_path)
}

pub(super) fn linux_symlinkat(target_ptr: u64, dirfd: i32, link_path_ptr: u64) -> u64 {
    let link_path = match linux_translate_at_path(dirfd, link_path_ptr).and_then(namespace_entry) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_symlink_translated(target_ptr, &link_path)
}

fn linux_symlink_translated(target_ptr: u64, link_path: &str) -> u64 {
    let target = match super::handlers::helpers::read_user_str_safe(target_ptr) {
        Some(target) if !target.is_empty() => target,
        Some(_) => return linux_err(ENOENT),
        None => return linux_err(EFAULT),
    };
    if fifo::metadata(link_path).is_some() || socket::unix::metadata(link_path).is_some() {
        return linux_err(EEXIST);
    }
    let _names = NameChange::begin(&[link_path]);
    match crate::fs::vfs::create_symlink(link_path, target) {
        Ok(()) => {
            linux_resolve_cache_invalidate_path(link_path);
            inotify::notify(link_path, inotify::CREATE);
            0
        }
        Err(crate::fs::vfs::FsError::AlreadyExists) => exists_already(link_path),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_mkdir(path_ptr: u64, mode: u64) -> u64 {
    let path = match linux_translate_user_path(path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_mkdir_translated(&path, mode)
}

pub(super) fn linux_mkdirat(dirfd: i32, path_ptr: u64, mode: u64) -> u64 {
    let path = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_mkdir_translated(&path, mode)
}

fn linux_mkdir_translated(path: &str, mode: u64) -> u64 {
    if let Err(error) = confined_change(&[path]) { return error; }
    if let Some(result) = devices::change_dir(path, true) { return result; }
    // Follow links in the parent directory. Even a dangling link at the
    // final component occupies the name and must cause EEXIST.
    let resolved = match linux_resolve_translated_path(path, false, true) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if fifo::metadata(&resolved).is_some() || socket::unix::metadata(&resolved).is_some() {
        return linux_err(EEXIST);
    }
    let _names = NameChange::begin(&[path, &resolved]);
    match crate::fs::vfs::mkdir_with_mode(&resolved, Some(creation_mode(mode, true))) {
        Ok(()) => {
            socket::unix::new_folder(&resolved);
            linux_resolve_cache_invalidate_path(path);
            if resolved != path {
                linux_resolve_cache_invalidate_path(&resolved);
            }
            inotify::notify(&resolved, inotify::CREATE | inotify::ISDIR);
            0
        }
        Err(crate::fs::vfs::FsError::AlreadyExists) => {
            if resolved != path {
                linux_resolve_cache_invalidate_path(path);
            }
            exists_already(&resolved)
        }
        Err(e) => linux_fs_err(e),
    }
}

/// EEXIST tells a program that the name is there. Whoever created it may not
/// have dropped the cached misses yet, so do it here: `mkdir -p` goes on with
/// the next folder at once.
fn exists_already(path: &str) -> u64 {
    linux_resolve_cache_invalidate_path(path);
    linux_err(EEXIST)
}

pub(super) fn linux_unlink_path(path_ptr: u64) -> u64 {
    let path = match linux_translate_user_path(path_ptr).and_then(namespace_entry) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_unlink_translated(&path, false)
}

pub(super) fn linux_rmdir_path(path_ptr: u64) -> u64 {
    let path = match linux_translate_user_path(path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    unlink_entry(path, true)
}

pub(super) fn linux_unlinkat(dirfd: i32, path_ptr: u64, flags: u64) -> u64 {
    if (flags & !LINUX_AT_REMOVEDIR) != 0 {
        return linux_err(EINVAL);
    }
    let path = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    unlink_entry(path, flags & LINUX_AT_REMOVEDIR != 0)
}

// Controller groups are virtual. Their ancestors are not ordinary
// directories in the underlying tmpfs, even in a private namespace.
fn unlink_entry(path: String, remove_dir: bool) -> u64 {
    if let Err(error) = confined_change(&[&path]) { return error; }
    if remove_dir {
        if let Some(result) = devices::change_dir(&path, false) { return result; }
    }
    match namespace_entry(path) {
        Ok(path) => linux_unlink_translated(&path, remove_dir),
        Err(errno) => linux_err(errno),
    }
}

/// Sockets, pipes, queues and groups have names of their own, which the file
/// system does not check. So the rules of a confined process come first.
fn confined_change(paths: &[&str]) -> Result<(), u64> {
    paths.iter().try_for_each(|path| crate::task::confinement::change(&linux_strip_rootfs(path))).map_err(linux_fs_err)
}

pub(super) fn linux_unlink_translated(path: &str, remove_dir: bool) -> u64 {
    if let Err(error) = confined_change(&[path]) { return error; }
    if mounts::readonly(path) { return linux_err(30); }
    if mounts::busy(path) {
        return linux_err(EBUSY);
    }
    if !remove_dir {
        if let Some(result) = mqueue::unlink_path(path) { return result; }
        if let Some(result) = socket::unix::unlink(path) { return result; }
    }
    if linux_is_protected_rootfs_path(path) {
        crate::serial_verbose_println!(
            "lxe linux unlink: blocked protected rootfs path '{}'",
            path
        );
        return linux_err(EBUSY);
    }
    if let Some(result) = fifo::unlink(path, remove_dir) {
        return result;
    }
    if remove_dir && (fifo::busy(path) || !socket::unix::children(path).is_empty()) {
        return linux_err(39); // ENOTEMPTY
    }
    let regular = match crate::fs::vfs::lstat(path) {
        Ok(st) => {
            let is_dir = st.file_type == crate::fs::file::FileType::Directory && !st.is_symlink;
            if remove_dir {
                if !is_dir {
                    let ret = linux_err(ENOTDIR);
                    trace::trace_path_op("rmdir", path, None, ret);
                    return ret;
                }
            } else if is_dir {
                let ret = linux_err(EISDIR);
                trace::trace_path_op("unlink", path, None, ret);
                return ret;
            }
            !st.is_symlink && st.file_type == crate::fs::file::FileType::Regular
        }
        Err(e) => {
            let ret = linux_fs_err(e);
            trace::trace_path_op(if remove_dir { "rmdir" } else { "unlink" }, path, None, ret);
            return ret;
        }
    };
    let _names = NameChange::begin(&[path]);
    let removed = opath::Leaving::before(path);
    #[cfg(target_arch = "x86_64")]
    let deletion = if regular {
        crate::fs::vfs::shm::unlink(path)
    } else {
        crate::fs::vfs::delete(path)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let deletion = crate::fs::vfs::delete(path);
    let ret = match deletion {
        Ok(()) => {
            removed.keep();
            opath::moved(path, None);
            inotify::notify(path, inotify::DELETE | if remove_dir { inotify::ISDIR } else { 0 });
            linux_resolve_cache_invalidate_path(path);
            0
        }
        Err(e) => linux_fs_err(e),
    };
    trace::trace_path_op(if remove_dir { "rmdir" } else { "unlink" }, path, None, ret);
    ret
}

/// System files of the Linux root appear to belong to the caller. macOS
/// programs see the native tree with its real owners.
pub(super) fn visible_owner(uid: u16) -> u32 {
    let mac = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::MacX86_64;
    if uid == 0 && !mac { handlers::sys_getuid() } else { uid as u32 }
}

fn linux_is_protected_rootfs_path(path: &str) -> bool {
    let rootfs = current_linux_rootfs();
    let normalized = crate::fs::path::normalize(path);
    if normalized == rootfs {
        return true;
    }
    if !linux_path_under_rootfs(&rootfs, &normalized) {
        return false;
    }
    let rel = &normalized[rootfs.len() + 1..];
    if rel.is_empty() {
        return true;
    }
    if rel.contains('/') {
        return false;
    }
    matches!(
        rel,
        "bin"
            | "boot"
            | "dev"
            | "etc"
            | "home"
            | "lib"
            | "lib64"
            | "proc"
            | "root"
            | "run"
            | "sbin"
            | "sys"
            | "tmp"
            | "usr"
            | "var"
    )
}

pub(super) fn linux_creat(path_ptr: u64, mode: u64) -> u64 {
    const O_CREAT_WRONLY_TRUNC: u64 = 0x40 | 0x01 | 0x200;
    linux_open(path_ptr, O_CREAT_WRONLY_TRUNC, mode)
}

pub(super) fn linux_truncate(path_ptr: u64, len: u64) -> u64 {
    // off_t is signed — reject negative lengths; the VFS path is fully u64
    // now, so no 4 GiB clamp is needed.
    if (len as i64) < 0 {
        return linux_err(EINVAL);
    }
    let path = match linux_translate_user_path(path_ptr)
        .and_then(|path| linux_resolve_translated_path(&path, true, false))
    {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let st = match crate::fs::vfs::stat(&path) {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    if st.file_type == crate::fs::file::FileType::Directory {
        return linux_err(EISDIR);
    }
    let denied = linux_check_access(&st, 2);
    if denied != 0 { return denied; }
    match crate::fs::vfs::truncate_to(&path, len) {
        Ok(()) => {
            inotify::notify(&path, inotify::MODIFY);
            0
        }
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_ftruncate(fd: u32, len: u64) -> u64 {
    use crate::fs::fd_table::FdKind;

    // off_t is signed — reject negative lengths; the VFS path is fully u64
    // now, so no 4 GiB clamp is needed.
    if (len as i64) < 0 {
        return linux_err(EINVAL);
    }
    let global_id = match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => match entry.kind {
            FdKind::File { global_id } => global_id,
            FdKind::LinuxPath { .. } | FdKind::None => return linux_err(EBADF),
            _ => return linux_err(EINVAL),
        },
        None => return linux_err(EBADF),
    };
    match crate::fs::vfs::get_fd_flags(global_id) {
        Ok(flags) if !flags.write => return linux_err(EINVAL),
        Err(e) => return linux_fs_err(e),
        _ => {}
    }
    match crate::fs::vfs::ftruncate_to(global_id, len) {
        Ok(()) => {
            inotify::modified(global_id, 1);
            0
        }
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_fallocate(fd: u32, mode: u64, offset: u64, len: u64) -> u64 {
    use crate::fs::fd_table::FdKind;

    const FALLOC_FL_KEEP_SIZE: u64 = 0x01;
    const SUPPORTED_MODE: u64 = FALLOC_FL_KEEP_SIZE;

    let signed_offset = offset as i64;
    let signed_len = len as i64;
    if signed_offset < 0 || signed_len <= 0 {
        return linux_err(EINVAL);
    }
    if (mode & !SUPPORTED_MODE) != 0 {
        return linux_err(EOPNOTSUPP);
    }

    let global_id = match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => match entry.kind {
            FdKind::File { global_id } => global_id,
            FdKind::None => return linux_err(EBADF),
            _ => return linux_err(EINVAL),
        },
        None => return linux_err(EBADF),
    };

    let flags = match crate::fs::vfs::get_fd_flags(global_id) {
        Ok(flags) => flags,
        Err(e) => return linux_fs_err(e),
    };
    if !flags.write {
        return linux_err(EBADF);
    }

    if (mode & FALLOC_FL_KEEP_SIZE) != 0 {
        return 0;
    }

    let Some(end) = offset.checked_add(len) else {
        return linux_err(EFBIG);
    };

    let current_size = match crate::fs::vfs::fstat(global_id) {
        Ok((_file_type, size, _position, _mtime)) => size,
        Err(e) => return linux_fs_err(e),
    };
    #[cfg(target_arch = "x86_64")]
    if let Some((file, _)) = crate::fs::vfs::shm::get(global_id) {
        if let Err(e) = file.data.lock().reserve(end) {
            return linux_fs_err(e);
        }
    }
    if end <= current_size {
        return 0;
    }

    match crate::fs::vfs::ftruncate_to(global_id, end) {
        Ok(()) => 0,
        Err(e) => linux_fs_err(e),
    }
}

/// Only members of the group, or CAP_FSETID, set the set-group-ID bit. Linux
/// leaves it out without an error.
fn settable_mode(mode: u64, gid: u16) -> u64 {
    use crate::task::{linux_identity::CAP_FSETID, scheduler};
    let member = || gid == scheduler::current_thread_gid()
        || scheduler::linux_group_member(gid as u32).unwrap_or(false)
        || scheduler::linux_capable(CAP_FSETID);
    if mode & 0o2000 != 0 && !member() { mode & !0o2000 } else { mode }
}

pub(super) fn linux_change_mode(path: &str, mode: u64) -> u64 {
    if let Some(id) = ptmx::slave_id(path) {
        return slave::chmod(path, id, mode);
    }
    let path = match linux_resolve_translated_path(path, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if let Some(result) = socket::unix::chmod(&path, mode as u32) {
        return result;
    }
    let st = match crate::fs::vfs::stat(&path) {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    let uid = crate::task::scheduler::current_thread_uid();
    if uid != st.uid && !crate::task::scheduler::linux_capable(crate::task::linux_identity::CAP_FOWNER) {
        return linux_err(EPERM);
    }
    let mode = settable_mode(mode, st.gid);
    let directory = st.file_type == crate::fs::file::FileType::Directory;
    let encoded = if tmpfs::volume(&path).is_some() {
        tmpfs::encode_mode(mode as u16, directory)
    } else {
        posix::encode(mode as u16, directory)
    };
    match crate::fs::vfs::set_mode(&path, encoded) {
        Ok(()) => {
            opath::update_mode(&path, encoded);
            inotify::notify(&path, inotify::ATTRIB | if directory { inotify::ISDIR } else { 0 });
            0
        }
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_chmod(path_ptr: u64, mode: u64) -> u64 {
    linux_fchmodat(LINUX_AT_FDCWD, path_ptr, mode, 0)
}

pub(super) fn linux_fchmod(fd: u32, mode: u64) -> u64 {
    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    if let crate::fs::fd_table::FdKind::LinuxSocket { socket_id } = entry.kind {
        return socket::chmod(socket_id, mode);
    }
    let crate::fs::fd_table::FdKind::File { global_id } = entry.kind else {
        return linux_err(EBADF);
    };
    chmod_file(global_id, mode)
}

pub(super) fn chmod_file(global_id: u32, mode: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    if mode & 0o111 != 0 {
        if let Some((file, _)) = crate::fs::vfs::shm::get(global_id) {
            if file.exec_sealed() { return linux_err(EPERM); }
        }
    }
    if let Some(file) = tmpfs::get(global_id) {
        if file.node.readonly()
            || crate::fs::vfs::get_fd_path(global_id).is_ok_and(|path| mounts::readonly(&path))
        {
            return linux_err(30);
        }
        let directory = file.node.stat().file_type == crate::fs::file::FileType::Directory;
        return file.node.chmod(tmpfs::encode_mode(mode as u16, directory)).map_or_else(linux_fs_err, |_| {
            if inotify::active() {
                if let Ok(path) = crate::fs::vfs::get_fd_path(global_id) {
                    inotify::changed(&path, inotify::ATTRIB);
                }
            }
            0
        });
    }
    let path = match crate::fs::vfs::path_for_metadata(global_id, false, false) {
        Ok(path) => path,
        Err(crate::fs::vfs::FsError::NotFound) => return chmod_nameless(global_id, mode),
        Err(e) => return linux_fs_err(e),
    };
    linux_change_mode(&path, mode)
}

/// A file that is open but has no name any more. Programs prepare a file this
/// way before they give it a name.
fn chmod_nameless(global_id: u32, mode: u64) -> u64 {
    use crate::{fs::vfs::nameless, task::{linux_identity::CAP_FOWNER, scheduler}};
    let Some((owner, _)) = nameless::rights(global_id) else {
        return linux_err(ENOENT);
    };
    if owner.0 != scheduler::current_thread_uid() && !scheduler::linux_capable(CAP_FOWNER) {
        return linux_err(EPERM);
    }
    nameless::set_rights(global_id, owner, posix::encode(settable_mode(mode, owner.1) as u16, false))
        .map_or_else(linux_fs_err, |_| 0)
}

fn chown_nameless(global_id: u32, uid: u32, gid: u32) -> u64 {
    use crate::fs::vfs::nameless;
    let Some((owner, mode)) = nameless::rights(global_id) else {
        return linux_err(ENOENT);
    };
    let owner = match new_owner(Owner { uid: owner.0, gid: owner.1 }, uid, gid) {
        Ok(Some(owner)) => owner,
        Ok(None) => return 0,
        Err(errno) => return linux_err(errno),
    };
    // As on Linux, the new owner does not inherit set-ID bits.
    let mode = posix::decode(mode).map_or(mode, |mode| posix::encode(mode & !0o6000, false));
    nameless::set_rights(global_id, owner, mode).map_or_else(linux_fs_err, |_| 0)
}

/// Owner and group that fstat reports. Where the file system stores none, the
/// file belongs to the caller.
fn descriptor_owner(global_id: u32) -> (u32, u32) {
    match crate::fs::vfs::nameless::owner(global_id) {
        Some((uid, gid)) => (visible_owner(uid), gid as u32),
        None => (handlers::sys_getuid(), handlers::sys_getgid()),
    }
}

pub(super) fn linux_fchmodat(dirfd: i32, path_ptr: u64, mode: u64, _flags: u64) -> u64 {
    let Some(raw) = handlers::helpers::read_user_str_safe(path_ptr) else {
        return linux_err(EFAULT);
    };
    if let Some(result) = linux_proc_at_path(dirfd, raw) {
        return match result {
            Ok(path) => procfs::chmod_descriptor(&path, mode).unwrap_or_else(|| linux_err(ENOENT)),
            Err(errno) => linux_err(errno),
        };
    }
    let path = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if let Some(result) = procfs::chmod_descriptor(&linux_strip_rootfs(&path), mode) {
        return result;
    }
    linux_change_mode(&path, mode)
}

pub(super) fn linux_chown(path_ptr: u64, uid: u32, gid: u32, follow: bool) -> u64 {
    let path = match linux_translate_user_path(path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if let Some(result) = procfs::chown_descriptor(&linux_strip_rootfs(&path), uid, gid, follow) {
        return result;
    }
    chown_path(&path, uid, gid, follow)
}

fn chown_path(path: &str, uid: u32, gid: u32, follow: bool) -> u64 {
    if let Some(id) = ptmx::slave_id(path) {
        return slave::chown(path, id, uid, gid);
    }
    match linux_resolve_translated_path(path, follow, false) {
        Ok(path) => linux_chown_translated(&path, uid, gid),
        Err(errno) => linux_err(errno),
    }
}

pub(super) fn linux_fchown(fd: u32, uid: u32, gid: u32) -> u64 {
    use crate::fs::fd_table::FdKind;
    let Some(entry) = crate::task::scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    // -1 leaves a field unchanged. For streams and device handles there
    // are no set-ID execution bits to clear and no backing disk pathname
    // to update. Validate the open description, even for this no-op.
    let preserve = uid == u32::MAX && gid == u32::MAX;
    let global_id = match entry.kind {
        FdKind::File { global_id } => global_id,
        FdKind::PipeRead { pipe_id } | FdKind::PipeWrite { pipe_id } | FdKind::PipeReadWrite { pipe_id } => {
            if preserve { return 0; }
            return crate::ipc::anon_pipe::fifo_info(pipe_id)
                .map_or_else(|| linux_err(EOPNOTSUPP), |info| fifo::chown(info, uid, gid));
        }
        FdKind::LinuxSocket { .. } | FdKind::Tty | FdKind::PtySlave { .. }
        | FdKind::UnixPty { .. } => return if preserve { 0 } else { linux_err(EOPNOTSUPP) },
        _ => return linux_err(EBADF),
    };
    match crate::fs::vfs::fstat(global_id) {
        Ok((crate::fs::file::FileType::Device, ..)) => {
            return if preserve { 0 } else { linux_err(EPERM) };
        }
        Ok(_) => {}
        Err(e) => return linux_fs_err(e),
    }
    let path = match crate::fs::vfs::get_fd_path(global_id) {
        Ok(path) => path,
        Err(crate::fs::vfs::FsError::NotFound) => return chown_nameless(global_id, uid, gid),
        Err(error) => return linux_fs_err(error),
    };
    linux_chown_translated(&path, uid, gid)
}

pub(super) fn linux_fchownat(dirfd: i32, path_ptr: u64, uid: u32, gid: u32, flags: u64) -> u64 {
    if flags & !(LINUX_AT_SYMLINK_NOFOLLOW | LINUX_AT_EMPTY_PATH) != 0 {
        return linux_err(EINVAL);
    }
    if flags & LINUX_AT_EMPTY_PATH != 0 && dirfd >= 0
        && handlers::helpers::read_user_str_safe(path_ptr).is_some_and(|path| path.is_empty())
    {
        return linux_fchown(dirfd as u32, uid, gid);
    }
    match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => chown_path(&path, uid, gid, flags & LINUX_AT_SYMLINK_NOFOLLOW == 0),
        Err(errno) => linux_err(errno),
    }
}

/// Owner and group as the file system stores them
#[derive(Clone, Copy)]
struct Owner {
    uid: u16,
    gid: u16,
}

/// Only CAP_CHOWN gives files away. An owner can choose one of their groups.
/// `None`: the file already has these IDs.
fn new_owner(st: Owner, uid: u32, gid: u32) -> Result<Option<(u16, u16)>, i32> {
    checked_owner(st, visible_owner(st.uid) as u16, uid, gid)
}

fn checked_owner(st: Owner, owner: u16, uid: u32, gid: u32) -> Result<Option<(u16, u16)>, i32> {
    use crate::task::{linux_identity::{CAP_CHOWN, OVERFLOW}, scheduler};
    let (caller, group) = (scheduler::current_thread_uid(), scheduler::current_thread_gid());
    // Owners are stored with 16 bits. As on such file systems under Linux, a
    // number above that becomes "nobody", so archives with one can be unpacked.
    let remapped = scheduler::current_linux_identity().scope.is_some();
    // A user namespace shows the caller under other numbers.
    let wanted = |id: u32, old: u16, shown: u32, own: u16| match id {
        u32::MAX => Ok(old),
        id if id == shown => Ok(own),
        id => match u16::try_from(id) {
            Ok(id) => Ok(id),
            Err(_) if remapped => Err(EINVAL),
            Err(_) => Ok(OVERFLOW),
        },
    };
    let new = (
        wanted(uid, owner, namespace::shown_id(current_linux_id(true), true), caller)?,
        wanted(gid, st.gid, namespace::shown_id(current_linux_id(false), false), group)?,
    );
    let same = new == (owner, st.gid);
    if same && (owner == caller || (uid, gid) == (u32::MAX, u32::MAX)) {
        return Ok(None);
    }
    if (new.0 != owner && !process::may_use_admin(&[new.0.into()], true))
        || (new.1 != st.gid && !process::may_use_admin(&[new.1.into()], false))
    {
        return Err(EPERM);
    }
    let may_join = new.1 == st.gid || new.1 == group
        || scheduler::linux_group_member(new.1 as u32).unwrap_or(false);
    if scheduler::linux_capable(CAP_CHOWN) || (st.uid == caller && new.0 == caller && may_join) {
        Ok(Some(new))
    } else {
        Err(EPERM)
    }
}

pub(super) fn linux_chown_translated(path: &str, uid: u32, gid: u32) -> u64 {
    if let Some(info) = fifo::metadata(path) {
        if mounts::readonly(path) { return linux_err(30); }
        return fifo::chown(info, uid, gid);
    }
    if let Some(result) = socket::unix::chown(path, uid, gid) {
        return result;
    }
    if mounts::readonly(path) { return linux_err(30); }
    let st = match crate::fs::vfs::lstat(path) {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    let (uid, gid) = match new_owner(Owner { uid: st.uid, gid: st.gid }, uid, gid) {
        Ok(Some(ids)) => ids,
        Ok(None) => return 0,
        Err(errno) => return linux_err(errno),
    };
    match crate::fs::vfs::set_owner(path, uid, gid) {
        Ok(()) => {
            inotify::changed(path, inotify::ATTRIB);
            0
        }
        Err(e) => linux_fs_err(e),
    }
}

/// The old call has three arguments. The fourth register holds anything.
pub(super) fn linux_faccessat(dirfd: i32, path_ptr: u64, mode: u64) -> u64 {
    linux_faccessat_impl(dirfd, path_ptr, mode, 0)
}

pub(super) fn linux_faccessat2(dirfd: i32, path_ptr: u64, mode: u64, flags: u64) -> u64 {
    linux_faccessat_impl(dirfd, path_ptr, mode, flags)
}

fn linux_faccessat_impl(dirfd: i32, path_ptr: u64, mode: u64, flags: u64) -> u64 {
    const ACCESS_MODE_MASK: u64 = 0x7; // R_OK | W_OK | X_OK
    const ALLOWED_FLAGS: u64 = LINUX_AT_SYMLINK_NOFOLLOW | LINUX_AT_EACCESS | LINUX_AT_EMPTY_PATH;

    if (mode & !ACCESS_MODE_MASK) != 0 || (flags & !ALLOWED_FLAGS) != 0 {
        return linux_err(EINVAL);
    }
    if path_ptr == 0 {
        return linux_err(EFAULT);
    }
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() && (flags & LINUX_AT_EMPTY_PATH) != 0 {
        if dirfd == LINUX_AT_FDCWD || crate::task::scheduler::current_fd_get(dirfd as u32).is_some()
        {
            return 0;
        }
        return linux_err(EBADF);
    }
    if raw_path.starts_with('/') || dirfd == LINUX_AT_FDCWD {
        let abs = follow_cwd(lookup_path!(&raw_path), false);
        if let Some((file, _)) = linux_proc_node(&abs) {
            return proc_access(&abs, file, mode);
        }
    } else if let Some(result) = linux_proc_at_path(dirfd, &raw_path) {
        return match result {
            Ok(abs) => linux_proc_node(&abs)
                .map_or_else(|| linux_err(ENOENT), |(file, _)| proc_access(&abs, file, mode)),
            Err(errno) => linux_err(errno),
        };
    }
    let path = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let follow_last = (flags & LINUX_AT_SYMLINK_NOFOLLOW) == 0;
    if let Some(ret) = ptmx::access(&path, mode) { return ret; }
    let resolved = match linux_resolve_translated_path(&path, follow_last, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_access_translated(&resolved, mode, follow_last)
}

fn linux_access_translated(path: &str, mode: u64, follow_last: bool) -> u64 {
    if let Some(result) = socket::unix::access(path, mode as u32) {
        return result;
    }
    if let Some(result) = fifo::access(path, mode) {
        return result;
    }
    let ret = if follow_last {
        crate::fs::vfs::stat(path)
    } else {
        crate::fs::vfs::lstat(path)
    };
    match ret {
        Ok(_) if mode & 2 != 0 && mounts::readonly(path) => linux_err(30),
        Ok(st) if mode & 1 != 0 && st.file_type == crate::fs::file::FileType::Regular
            && tmpfs::volume(path).is_some_and(|(ram, _)| ram.quota.noexec) => linux_err(EACCES),
        Ok(st) if mode != 0 && st.file_type == crate::fs::file::FileType::Device => {
            if let Some(node) = tmpfs::node(path).filter(|n| n.rdev() != 0) {
                return node.check(mode as u16).map_or_else(linux_fs_err, |_| 0);
            }
            linux_check_access(&st, mode)
        }
        Ok(st) => match crate::fs::vfs::foreign::access(path, &st, mode & 4 != 0, mode & 2 != 0) {
            None => match linux_check_access(&st, mode) {
                // Tools of an approved installation ask before they rebuild a cache.
                refused if refused != 0 && mode & 1 == 0 && crate::fs::vfs::maintains(path) => 0,
                answer => answer,
            },
            Some(Ok(())) => linux_check_access(&st, mode & 1),
            Some(Err(_)) => linux_err(EACCES),
        },
        Err(crate::fs::vfs::FsError::NotFound) => linux_err(ENOENT),
        Err(crate::fs::vfs::FsError::PermissionDenied) => linux_err(EACCES),
        Err(e) => linux_fs_err(e),
    }
}

pub(super) fn linux_check_access(st: &crate::fs::vfs::StatResult, mode: u64) -> u64 {
    const X_OK: u64 = 1;
    const W_OK: u64 = 2;
    const R_OK: u64 = 4;

    if mode == 0 {
        return 0;
    }

    let type_val = if st.is_symlink {
        3
    } else {
        match st.file_type {
            crate::fs::file::FileType::Directory => 1,
            crate::fs::file::FileType::Device => 2,
            _ => 0,
        }
    };
    let bits = linux_visible_mode(type_val, st.mode as u32);
    let uid = crate::task::scheduler::current_thread_uid();
    let gid = crate::task::scheduler::current_thread_gid();

    if crate::task::scheduler::linux_capable(crate::task::linux_identity::CAP_DAC_OVERRIDE) {
        if (mode & X_OK) != 0 && (bits & 0o111) == 0 {
            return linux_err(EACCES);
        }
        return 0;
    }

    // Native programs create entries without a POSIX mode, and the shown one is
    // made up. Programs ask before they save, so answer as opening the entry
    // or creating a name in it would, with the owner that stat shows.
    let made_up = crate::fs::permissions::posix::decode(st.mode).is_none()
        && crate::task::scheduler::current_thread_abi().is_linux();
    if made_up && mode & W_OK != 0 && st.file_type == crate::fs::file::FileType::Directory
        && !crate::fs::permissions::check_permission(st.uid, st.gid, st.mode, crate::fs::permissions::PERM_CREATE)
    {
        return linux_err(EACCES);
    }
    let owner = if made_up { visible_owner(st.uid) } else { st.uid as u32 };
    let shift = if uid as u32 == owner {
        6
    } else if gid == st.gid || crate::task::scheduler::linux_group_member(st.gid as u32).unwrap_or(false) {
        3
    } else {
        0
    };
    let class_bits = (bits >> shift) & 0o7;
    let mut required = 0u32;
    if (mode & R_OK) != 0 {
        required |= 0o4;
    }
    if (mode & W_OK) != 0 {
        required |= 0o2;
    }
    if (mode & X_OK) != 0 {
        required |= 0o1;
    }
    if (class_bits & required) == required {
        0
    } else {
        linux_err(EACCES)
    }
}

pub(super) fn linux_getdents64(fd: u32, dirent_ptr: u64, count: u64) -> u64 {
    if dirent_ptr == 0 || count < 24 || count > u32::MAX as u64 {
        return linux_err(EFAULT);
    }
    if !super::handlers::helpers::is_user_range_accessible(dirent_ptr, count) {
        return linux_err(EFAULT);
    }
    let entry = match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    let global_id = match entry.kind {
        crate::fs::fd_table::FdKind::LinuxProc {
            file,
            pid,
            position,
            ..
        } => return linux_getdents64_proc(fd, file, pid, position, dirent_ptr, count),
        crate::fs::fd_table::FdKind::File { global_id } => global_id,
        _ => return linux_err(EBADF),
    };
    let (file_type, _size, position, _mtime) = match crate::fs::vfs::fstat(global_id) {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    if file_type != crate::fs::file::FileType::Directory {
        return linux_err(ENOTTY);
    }
    let start = position as usize;
    let (mut path, listing) = match directory_listing(global_id, start) {
        Ok(found) => found,
        Err(e) => return linux_fs_err(e),
    };
    let mut written = 0usize;
    let mut next_index = start;
    for (idx, &(ref name, dtype, ino)) in listing.iter().enumerate().skip(start) {
        let reclen = align_up(19 + name.len() + 1, 8);
        if written + reclen > count as usize {
            break;
        }
        let ino = ino.unwrap_or_else(|| linux_dirent_inode(&mut path, name));
        let name = name.as_bytes();
        let base = dirent_ptr + written as u64;
        unsafe {
            write_u64(base, 0, ino);
            write_u64(base, 8, (idx + 1) as u64);
            *((base + 16) as *mut u16) = reclen as u16;
            *((base + 18) as *mut u8) = dtype;
            core::ptr::copy_nonoverlapping(name.as_ptr(), (base + 19) as *mut u8, name.len());
            *((base + 19 + name.len() as u64) as *mut u8) = 0;
            if reclen > 20 + name.len() {
                core::ptr::write_bytes(
                    (base + 20 + name.len() as u64) as *mut u8,
                    0,
                    reclen - 20 - name.len(),
                );
            }
        }
        written += reclen;
        next_index = idx + 1;
    }
    let _ = crate::fs::vfs::lseek(global_id, next_index as i64, 0);
    written as u64
}

pub(super) fn linux_getdents(fd: u32, dirent_ptr: u64, count: u64) -> u64 {
    if dirent_ptr == 0 || count < 24 || count > u32::MAX as u64 {
        return linux_err(EFAULT);
    }
    if !super::handlers::helpers::is_user_range_accessible(dirent_ptr, count) {
        return linux_err(EFAULT);
    }
    let entry = match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    let global_id = match entry.kind {
        crate::fs::fd_table::FdKind::LinuxProc {
            file,
            pid,
            position,
            ..
        } => return linux_getdents_proc(fd, file, pid, position, dirent_ptr, count),
        crate::fs::fd_table::FdKind::File { global_id } => global_id,
        _ => return linux_err(EBADF),
    };
    let (file_type, _size, position, _mtime) = match crate::fs::vfs::fstat(global_id) {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    if file_type != crate::fs::file::FileType::Directory {
        return linux_err(ENOTTY);
    }
    let start = position as usize;
    let (mut path, listing) = match directory_listing(global_id, start) {
        Ok(found) => found,
        Err(e) => return linux_fs_err(e),
    };
    let mut written = 0usize;
    let mut next_index = start;
    for (idx, &(ref name, dtype, ino)) in listing.iter().enumerate().skip(start) {
        let reclen = align_up(18 + name.len() + 2, 8);
        if written + reclen > count as usize {
            break;
        }
        let ino = ino.unwrap_or_else(|| linux_dirent_inode(&mut path, name));
        let name = name.as_bytes();
        let base = dirent_ptr + written as u64;
        unsafe {
            write_u64(base, 0, ino);
            write_u64(base, 8, (idx + 1) as u64);
            *((base + 16) as *mut u16) = reclen as u16;
            core::ptr::copy_nonoverlapping(name.as_ptr(), (base + 18) as *mut u8, name.len());
            *((base + 18 + name.len() as u64) as *mut u8) = 0;
            *((base + reclen as u64 - 1) as *mut u8) = dtype;
            if reclen > 19 + name.len() {
                core::ptr::write_bytes(
                    (base + 19 + name.len() as u64) as *mut u8,
                    0,
                    reclen - 20 - name.len(),
                );
            }
        }
        written += reclen;
        next_index = idx + 1;
    }
    let _ = crate::fs::vfs::lseek(global_id, next_index as i64, 0);
    written as u64
}

/// Path and entries of an open directory. Reading from the start takes a new
/// list. Later calls go on in it, so removing files meanwhile, as `rm -r` in
/// Node does, never makes a reader skip others.
fn directory_listing(
    global_id: u32, start: usize,
) -> Result<(String, alloc::sync::Arc<crate::fs::file::Listing>), crate::fs::vfs::FsError> {
    let mut path = crate::fs::vfs::get_fd_path(global_id)?;
    if start != 0 {
        if let Some(listing) = crate::fs::vfs::listing(global_id) {
            return Ok((path, listing));
        }
    }
    let entries = crate::fs::vfs::read_dir(&path)?;
    let root = current_linux_rootfs();
    let cases = case_names::of(&root).is_some_and(|c| c.contains(&root, &path));
    let pipes = fifo::children(&path);
    let sockets = socket::unix::children(&path);
    // Keep the names from the filesystem instead of copying each into a second allocation.
    let mut listing = crate::fs::file::Listing::with_capacity(entries.len() + pipes.len() + sockets.len() + 2);
    listing.push((String::from("."), 4, None));
    listing.push((String::from(".."), 4, None));
    for entry in entries {
        if matches!(entry.name.as_str(), "." | "..") || !user_folders::listed(&path, &entry.name) {
            continue;
        }
        let kind = linux_dir_type(&entry);
        let mut name = entry.name;
        let mut ino = None;
        if cases {
            let len = case_names::shown(&name).len();
            if len != name.len() {
                // Inodes refer to the stored name, before stripping the case suffix.
                ino = Some(linux_dirent_inode(&mut path, &name));
                name.truncate(len);
            }
        }
        listing.push((name, kind, ino));
    }
    listing.extend(pipes.into_iter().map(|(name, ino)| (name, 1, Some(ino as u64))));
    listing.extend(sockets.into_iter().map(|(name, ino)| (name, 12, Some(ino as u64))));
    let listing = alloc::sync::Arc::new(listing);
    crate::fs::vfs::set_listing(global_id, listing.clone());
    Ok((path, listing))
}

/// Reuse the local directory path buffer across entries in one getdents call.
fn linux_dirent_inode(parent: &mut String, name: &str) -> u64 {
    if name == "." {
        return linux_stat_identity(parent).1.max(1);
    }
    if name == ".." {
        // The parent of the guest root has the same inode as the root.
        if parent.as_str() == current_linux_rootfs() {
            return linux_stat_identity(parent).1.max(1);
        }
        let parent_path = match parent.rfind('/') {
            Some(0) | None => "/",
            Some(pos) => &parent[..pos],
        };
        return linux_stat_identity(parent_path).1.max(1);
    }
    let len = parent.len();
    if parent.as_str() != "/" {
        parent.push('/');
    }
    parent.push_str(name);
    let ino = linux_stat_identity(parent).1.max(1);
    parent.truncate(len);
    ino
}

fn linux_fd_metadata_times(global_id: u32) -> Option<crate::fs::timestamps::FileTimes> {
    let path = crate::fs::vfs::get_fd_path(global_id).ok()?;
    if !trace::path_interesting(&path) {
        return None;
    }
    crate::fs::vfs::stat(&path).ok().map(|st| st.times)
}

pub(super) fn linux_statfs(path_ptr: u64, buf_ptr: u64) -> u64 {
    if buf_ptr == 0 {
        return linux_err(EFAULT);
    }
    let raw_path = match super::handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) => path,
        None => return linux_err(EFAULT),
    };
    if raw_path.is_empty() {
        return linux_err(ENOENT);
    }
    let abs = follow_cwd(lookup_path!(raw_path), false);
    if let Some((file, id)) = linux_proc_node(&abs) {
        return virtual_statfs(file, id, buf_ptr);
    }
    let translated = linux_translate_absolute_path(&abs);
    let path = match linux_resolve_translated_path(&translated, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    linux_statfs_translated(&path, buf_ptr)
}

pub(super) fn linux_fstatfs(fd: u32, buf_ptr: u64) -> u64 {
    use crate::fs::fd_table::FdKind;
    let path = match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
        Some(FdKind::LinuxProc { file, pid, .. }) => return virtual_statfs(file, pid, buf_ptr),
        Some(FdKind::LinuxPath { id }) => {
            if let Some((node, readonly)) = opath::ram(id) {
                let readonly = readonly || opath::attached_path(id, false).is_ok_and(|path| mounts::readonly(&path));
                return ram_statfs(buf_ptr, &node.quota, readonly);
            }
            opath::attached_path(id, false)
        }
        Some(FdKind::File { global_id }) => {
            if let Some(file) = tmpfs::get(global_id) {
                let readonly = file.node.readonly()
                    || crate::fs::vfs::get_fd_path(global_id).is_ok_and(|path| mounts::readonly(&path));
                return ram_statfs(buf_ptr, &file.node.quota, readonly);
            }
            #[cfg(target_arch = "x86_64")]
            if let Some((file, _)) = crate::fs::vfs::shm::get(global_id) {
                use crate::fs::vfs::shm::{DEVICE, MAX_SHM_BYTES};
                let free = MAX_SHM_BYTES.saturating_sub(file.data.lock().object.frames().len() as u64 * 4096);
                return write_statfs(buf_ptr, 0x0102_1994, DEVICE, MAX_SHM_BYTES, free);
            }
            crate::fs::vfs::get_fd_path(global_id).map_err(fs_errno)
        }
        _ => return linux_err(EBADF),
    };
    match path {
        Ok(path) => linux_statfs_translated(&path, buf_ptr),
        Err(errno) => linux_err(errno),
    }
}

fn virtual_statfs(file: u16, id: u32, ptr: u64) -> u64 {
    if matches!(file, mqueue::DIR | mqueue::FD | mqueue::ENTRY) { return write_statfs(ptr, 0x19800202, 62, 0, 0); }
    if devices::mounted(file) { return write_statfs(ptr, 0x27e0_eb, devices::dev(id), 0, 0); }
    if namespace_type(file).is_some() {
        return write_statfs(ptr, 0x6E73_6673, 0, 0, 0);
    }
    let device = file & !(PROC_WRITABLE | PROC_WRITEONLY) == LINUX_DEV_URANDOM;
    write_statfs(ptr, if device { 0x0102_1994 } else { 0x9fa0 }, 0, 0, 0)
}

pub(super) fn ram_statfs(ptr: u64, quota: &tmpfs::Quota, readonly: bool) -> u64 {
    if quota.devpts.is_some() {
        return write_statfs_info(ptr, 0x1cd1, quota.dev, 0, 0, None, 2 | 8);
    }
    if quota.sysfs {
        return write_statfs_info(ptr, 0x6265_6572, quota.dev, 0, 0, None, 1 | 2 | 4 | 8);
    }
    if quota.squashfs {
        let used = (quota.max_pages - quota.free_pages()) * tmpfs::PAGE;
        return write_statfs_info(ptr, 0x7371_7368, quota.dev, used as u64, 0, Some(quota), 1);
    }
    write_statfs_info(ptr, 0x0102_1994, quota.dev, (quota.max_pages * tmpfs::PAGE) as u64,
        (quota.free_pages() * tmpfs::PAGE) as u64, Some(quota), u32::from(readonly))
}

fn linux_statfs_translated(path: &str, buf_ptr: u64) -> u64 {
    if let Some((ram, _)) = tmpfs::volume(path) {
        return ram_statfs(buf_ptr, &ram.quota, ram.readonly);
    }
    // VFS statfs accepts a mount point, not an arbitrary pathname. Match
    // complete components so a nested volume never reports root capacity.
    let mount = crate::fs::vfs::list_mounts().into_iter()
        .filter(|(root, _, _)| root == "/" || linux_path_under_rootfs(root, path))
        .max_by_key(|(root, _, _)| root.len());
    let Some((root, name, device)) = mount else {
        return linux_err(ENODEV);
    };
    if name == "devfs" {
        return write_statfs(buf_ptr, 0x0102_1994, device, 0, 0);
    }
    let Some(stats) = crate::fs::vfs::statfs(&root) else {
        return linux_err(EOPNOTSUPP);
    };
    let magic = match name {
        "exfat" => 0x2011_bab0,
        "fat16" => 0x4d44,
        "iso9660" => 0x9660,
        "ntfs" => 0x5346_544e,
        "fuse" => 0x6573_5546,
        _ => 0, // No matching Linux magic.
    };
    write_statfs_info(buf_ptr, magic, device, stats.total_bytes, stats.free_bytes, None, mounts::disk_flags(path))
}

pub(super) const I386_STATFS64_SIZE: u64 = 84;

// i386 statfs64 uses 32-bit words surrounding five unpadded u64 counts.
// fsid is eight bytes on both ABIs. The VFS has no inode counts to report.
fn write_statfs(ptr: u64, magic: u32, device: u32, total: u64, free: u64) -> u64 {
    write_statfs_info(ptr, magic, device, total, free, None, 0)
}

fn write_statfs_info(ptr: u64, magic: u32, device: u32, total: u64, free: u64, ram: Option<&tmpfs::Quota>, mount_flags: u32) -> u64 {
    const BLOCK: u64 = 4096;
    let compat = compat32();
    let size = if compat { I386_STATFS64_SIZE } else { 120 };
    if ptr == 0 || !handlers::helpers::is_user_range_writable(ptr, size) {
        return linux_err(EFAULT);
    }
    let width = if compat { 4 } else { 8 };
    let counts = width * 2;
    let fsid = counts + 5 * 8;
    unsafe {
        core::ptr::write_bytes(ptr as *mut u8, 0, size as usize);
        // All word values fit in their low 32 bits on little-endian x86.
        write_u32(ptr, 0, magic);
        write_u32(ptr, width, BLOCK as u32);
        write_u64(ptr, counts, total / BLOCK);
        write_u64(ptr, counts + 8, free / BLOCK);
        write_u64(ptr, counts + 16, free / BLOCK);
        write_u32(ptr, fsid, device);
        write_u32(ptr, fsid + 8, 255);
        write_u32(ptr, fsid + 8 + width, BLOCK as u32);
        let mut flags = 0x20 | mount_flags; // ST_VALID
        if let Some(quota) = ram {
            let (nodes, free) = if quota.squashfs {
                (quota.max_nodes - quota.free_nodes(), 0)
            } else {
                (quota.max_nodes, quota.free_nodes())
            };
            write_u64(ptr, counts + 24, nodes as u64);
            write_u64(ptr, counts + 32, free as u64);
            flags |= 2; // ST_NOSUID
            if !quota.devtmpfs && !quota.char_devices { flags |= 4; } // ST_NODEV
            if quota.noexec { flags |= 8; }
        }
        write_u32(ptr, fsid + 8 + width * 2, flags);
    }
    0
}

// Authorize the operation before asking the filesystem. LXE filesystems
// still cannot store or load executable capability attributes.
fn check_xattr_write(name_ptr: u64) -> Result<(), i32> {
    let name = handlers::helpers::read_user_str_safe(name_ptr).ok_or(EFAULT)?;
    if name == "security.capability" {
        use crate::task::{linux_identity::CAP_SETFCAP, scheduler};
        let identity = scheduler::current_linux_identity();
        if identity.scope.is_some() || current_linux_id(true) != 0
            || identity.root_effective & CAP_SETFCAP == 0 {
            return Err(EPERM);
        }
    }
    Ok(())
}

pub(super) fn linux_setxattr(
    path_ptr: u64,
    name_ptr: u64,
    _value_ptr: u64,
    _size: u64,
    _flags: u64,
    nofollow: bool,
) -> u64 {
    match linux_check_xattr_path(path_ptr, nofollow) {
        Ok(()) => {}
        Err(errno) => return linux_err(errno),
    }
    if let Err(errno) = check_xattr_write(name_ptr) {
        return linux_err(errno);
    }
    linux_err(EOPNOTSUPP)
}

pub(super) fn linux_fsetxattr(
    fd: u32,
    name_ptr: u64,
    _value_ptr: u64,
    _size: u64,
    _flags: u64,
) -> u64 {
    if crate::task::scheduler::current_fd_get(fd).is_none() {
        return linux_err(EBADF);
    }
    if let Err(errno) = check_xattr_write(name_ptr) {
        return linux_err(errno);
    }
    linux_err(EOPNOTSUPP)
}

pub(super) fn linux_getxattr(
    path_ptr: u64,
    name_ptr: u64,
    _value_ptr: u64,
    _size: u64,
    nofollow: bool,
) -> u64 {
    match linux_check_xattr_path(path_ptr, nofollow) {
        Ok(()) => {}
        Err(errno) => return linux_err(errno),
    }
    if name_ptr == 0 || super::handlers::helpers::read_user_str_safe(name_ptr).is_none() {
        return linux_err(EFAULT);
    }
    linux_err(ENODATA)
}

pub(super) fn linux_fgetxattr(fd: u32, name_ptr: u64, _value_ptr: u64, _size: u64) -> u64 {
    if crate::task::scheduler::current_fd_get(fd).is_none() {
        return linux_err(EBADF);
    }
    if name_ptr == 0 || super::handlers::helpers::read_user_str_safe(name_ptr).is_none() {
        return linux_err(EFAULT);
    }
    linux_err(ENODATA)
}

pub(super) fn linux_listxattr(path_ptr: u64, list_ptr: u64, size: u64, nofollow: bool) -> u64 {
    match linux_check_xattr_path(path_ptr, nofollow) {
        Ok(()) => {}
        Err(errno) => return linux_err(errno),
    }
    if list_ptr != 0 && size != 0 && !handlers::helpers::is_user_range_accessible(list_ptr, size) {
        return linux_err(EFAULT);
    }
    0
}

pub(super) fn linux_flistxattr(fd: u32, list_ptr: u64, size: u64) -> u64 {
    if crate::task::scheduler::current_fd_get(fd).is_none() {
        return linux_err(EBADF);
    }
    if list_ptr != 0 && size != 0 && !handlers::helpers::is_user_range_accessible(list_ptr, size) {
        return linux_err(EFAULT);
    }
    0
}

pub(super) fn linux_removexattr(path_ptr: u64, name_ptr: u64, nofollow: bool) -> u64 {
    match linux_check_xattr_path(path_ptr, nofollow) {
        Ok(()) => {}
        Err(errno) => return linux_err(errno),
    }
    if let Err(errno) = check_xattr_write(name_ptr) {
        return linux_err(errno);
    }
    linux_err(ENODATA)
}

pub(super) fn linux_fremovexattr(fd: u32, name_ptr: u64) -> u64 {
    if crate::task::scheduler::current_fd_get(fd).is_none() {
        return linux_err(EBADF);
    }
    if let Err(errno) = check_xattr_write(name_ptr) {
        return linux_err(errno);
    }
    linux_err(ENODATA)
}

fn linux_check_xattr_path(path_ptr: u64, nofollow: bool) -> Result<(), i32> {
    if path_ptr == 0 {
        return Err(EFAULT);
    }
    let raw_path = super::handlers::helpers::read_user_str_safe(path_ptr).ok_or(EFAULT)?;
    if raw_path.is_empty() {
        return Err(ENOENT);
    }
    let abs = linux_lookup_path(raw_path)?;
    if linux_proc_file_id(&abs).is_some() {
        return Ok(());
    }
    let path = linux_translate_path(&abs);
    let path = linux_resolve_translated_path(&path, !nofollow, false)?;
    let ret = if nofollow {
        crate::fs::vfs::lstat(&path)
    } else {
        crate::fs::vfs::stat(&path)
    };
    ret.map(|_| ()).map_err(fs_errno)
}
