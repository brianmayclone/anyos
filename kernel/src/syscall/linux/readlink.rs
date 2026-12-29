//! The target of a symbolic link: readlink and readlinkat, also for the links
//! of /proc and those that belong to an open descriptor (`opath.rs`).
use super::case_names::namespace_entry;
use super::*;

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
