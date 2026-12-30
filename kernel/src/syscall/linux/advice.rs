//! readahead and fadvise64 share the WILLNEED path.
use super::*;
use crate::fs::{fd_table::FdKind, vfs};

const WILLNEED: u32 = 3;

pub(super) fn advise(fd: u32, offset: u64, len: u64, advice: Option<u32>) -> u64 {
    let read = advice.is_none();
    let kind = crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind);
    match kind {
        None | Some(FdKind::None | FdKind::LinuxPath { .. }) => return linux_err(EBADF),
        Some(FdKind::PipeWrite { .. }) if read => return linux_err(EBADF),
        Some(FdKind::PipeRead { .. } | FdKind::PipeWrite { .. } | FdKind::PipeReadWrite { .. }) => {
            return linux_err(if read { EINVAL } else { ESPIPE });
        }
        Some(FdKind::LinuxProc { file, .. }) if read && file & PROC_WRITEONLY != 0 => {
            return linux_err(EBADF)
        }
        _ => {}
    }
    if advice.is_some_and(|a| a > 5 || (len as i64) < 0) {
        return linux_err(EINVAL);
    }
    // Other valid access-pattern hints need no action on this cache.
    if advice.is_some_and(|a| a != WILLNEED) {
        return 0;
    }
    match kind {
        Some(FdKind::File { global_id }) => {
            match vfs::prefetch::request(global_id, offset, len as i64, read) {
                Err(vfs::FsError::BadFd) => linux_err(EBADF),
                Err(_) if read => linux_err(EINVAL),
                _ => 0,
            }
        }
        Some(FdKind::LinuxProc { file, .. })
            if (len as i64) >= 0
                && file & !PROC_WRITABLE != LINUX_DEV_URANDOM
                && !linux_proc_is_dir(file & !PROC_WRITABLE) =>
        {
            0
        }
        _ if read => linux_err(EINVAL),
        _ => 0,
    }
}
