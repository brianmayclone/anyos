// SPDX-License-Identifier: MIT
//! `aos` for Linux and macOS programs: syscall(0x4159434d, op, a, b), see
//! `handlers::commands`.
use super::*;
use crate::fs::fd_table::{FdEntry, FdKind};
use crate::syscall::handlers::io::BROKEN_STREAM;

const ECONNRESET: i32 = 104;

pub(super) fn dispatch(op: u64, a: u64, b: u64) -> u64 {
    handlers::commands::dispatch(op, a, b, || user_folders::native_folder(linux_translate_path("."))).unwrap_or_else(linux_err)
}

/// Input or output of a native program through a terminal or a socket that a
/// Linux program gave it.
pub(crate) fn stream(fd: u32, entry: FdEntry, ptr: u64, len: u32, write: bool) -> u32 {
    let result = match entry.kind {
        FdKind::UnixPty { end } => ptmx::transfer(end, ptr, len as u64, entry.flags.nonblock, write),
        FdKind::LinuxSocket { .. } if write => socket::socket_write(fd, ptr, len as u64),
        FdKind::LinuxSocket { .. } => socket::socket_read(fd, ptr, len as u64),
        _ => return u32::MAX,
    };
    match -(result as i64) as i32 {
        ..=0 => result as u32,
        EAGAIN => crate::syscall::handlers::io::EAGAIN_SENTINEL,
        EPIPE | ECONNRESET if write => BROKEN_STREAM,
        // The other side of the terminal or the connection is gone.
        EIO | ECONNRESET => 0,
        _ => u32::MAX,
    }
}
