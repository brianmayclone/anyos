//! Native calls around the user that runs the Linux programs of root: who is at
//! the other end of a connection, and the change of the folder for lxed.
use super::*;
use crate::fs::vfs::{linux_home, FsError};

pub(super) fn native(op: u64, fd: u32, ptr: u64) -> u32 {
    match op {
        18 => picture_memory::user(fd, ptr != 0).map_or(u32::MAX, u32::from),
        _ if !crate::task::scheduler::current_thread_is_root() => u32::MAX,
        // Only lxed, when nobody can reach the folder, see linux_home.
        19 => match linux_home::give() {
            Ok([folders, left]) => {
                if ptr != 0 {
                    if !handlers::helpers::is_user_range_writable(ptr, 4) {
                        return handlers::helpers::fs_err(FsError::InvalidPath);
                    }
                    unsafe { core::ptr::write_unaligned(ptr as *mut u32, folders) };
                }
                left.min(i32::MAX as u32)
            }
            Err(e) => handlers::helpers::fs_err(e),
        },
        _ => {
            let Some(path) = handlers::helpers::read_user_str_safe(ptr) else { return linux_err(EFAULT) as u32 };
            match linux_home::before_rename(&alloc::string::String::from(path)) {
                Ok(()) => 0,
                Err(e) => handlers::helpers::fs_err(e),
            }
        }
    }
}

/// The user at the other end when it connected.
pub(in crate::syscall::linux) fn unix_user(fd: u32) -> Option<u16> {
    match socket_entry(fd_socket_id(fd).ok()?)?.state {
        LinuxSocketState::UnixPair { peer, .. } => Some(peer.uid),
        _ => None,
    }
}
