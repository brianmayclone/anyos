// SPDX-License-Identifier: MIT
//! fchmodat2(2). The older fchmodat has no flags, so the C library asks here
//! first whenever a program wants to leave links alone.
use super::*;

pub(super) fn chmod(dirfd: i32, path_ptr: u64, mode: u64, flags: u64) -> u64 {
    if flags & !(LINUX_AT_SYMLINK_NOFOLLOW | LINUX_AT_EMPTY_PATH) != 0 {
        return linux_err(EINVAL);
    }
    let Some(empty) = handlers::helpers::read_user_str_safe(path_ptr).map(str::is_empty) else {
        return linux_err(EFAULT);
    };
    if empty {
        if flags & LINUX_AT_EMPTY_PATH == 0 {
            return linux_err(ENOENT);
        }
        if dirfd != LINUX_AT_FDCWD {
            return of_descriptor(dirfd, mode);
        }
    } else if flags & LINUX_AT_SYMLINK_NOFOLLOW != 0 {
        match is_link(dirfd, path_ptr) {
            // The mode of a link means nothing, also on Linux.
            Ok(true) => return linux_err(EOPNOTSUPP),
            Ok(false) => {}
            Err(errno) => return linux_err(errno),
        }
    }
    linux_fchmodat(dirfd, path_ptr, mode, 0)
}

/// Unlike fchmod this includes descriptors opened with O_PATH.
fn of_descriptor(fd: i32, mode: u64) -> u64 {
    use crate::{fs::fd_table::FdKind, task::scheduler};
    match scheduler::current_fd_get(fd as u32).map(|entry| entry.kind) {
        Some(FdKind::LinuxPath { id }) => opath::chmod(id, mode),
        _ => linux_fchmod(fd as u32, mode),
    }
}

fn is_link(dirfd: i32, path_ptr: u64) -> Result<bool, i32> {
    let path = linux_translate_at_path(dirfd, path_ptr)?;
    let path = linux_resolve_translated_path(&path, false, false)?;
    // Sockets, pipes and the entries of /proc have no file there.
    Ok(crate::fs::vfs::lstat(&path).is_ok_and(|st| st.is_symlink))
}
