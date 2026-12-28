//! Shared memory of Linux programs for a native display server, which gets
//! whole pictures there instead of over the connection (MIT-SHM of X11).
//!
//! The server names the connection and the segment. What counts are the
//! rights of the program at the other end of the connection, never those of
//! the server. That program must descend from the server, like the clients
//! of its local sockets.
use super::*;
use crate::{ipc::shared_memory::sysv, task::scheduler};

/// Arguments and results of `attach`, in the memory of the server.
const WORDS: usize = 3;

/// Map a segment. `args` has its number, 1 for reading only, and 1 if the
/// connection is a descriptor of a local socket. Address and size replace the
/// first two.
pub(super) fn attach(connection: u32, args: u64) -> u64 {
    if !handlers::helpers::is_user_range_writable(args, 8 * WORDS as u64) {
        return linux_err(EFAULT);
    }
    // SAFETY: checked above. Unaligned addresses are allowed.
    let [segment, read_only, local] = unsafe { core::ptr::read_unaligned(args as *const [u64; WORDS]) };
    let Ok(segment) = u32::try_from(segment) else { return linux_err(EINVAL) };
    let program = if local == 0 { crate::net::tcp::loopback_peer(connection) } else { socket::unix_peer(connection) };
    let Some((space, user)) = program.and_then(scheduler::linux_child_ipc) else { return linux_err(EACCES) };
    let attached = sysv::status(space, user.into(), segment)
        .and_then(|status| Ok((sysv::attach(space, user.into(), segment, read_only != 0)?, status.bytes)));
    let (address, bytes) = match attached {
        Ok(found) => found,
        Err(errno) => return linux_err(errno),
    };
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&address.to_ne_bytes());
    out[8..].copy_from_slice(&(bytes as u64).to_ne_bytes());
    if !handlers::helpers::copy_to_user_bytes(args, &out, out.len()) {
        sysv::detach(address);
        return linux_err(EFAULT);
    }
    0
}

pub(super) fn detach(address: u64) -> u64 {
    if sysv::detach(address) { 0 } else { linux_err(EINVAL) }
}

/// The user at the other end of a connection, or none if that is no Linux
/// program on this computer.
pub(super) fn user(connection: u32, local: bool) -> Option<u16> {
    if local { socket::unix_user(connection) } else { crate::net::tcp::loopback_user(connection) }
}

/// Whether the program at the other end of a connection descends from the
/// server. Everyone on this computer can connect over TCP.
pub(super) fn is_own_program(connection: u32, local: bool) -> bool {
    let program = if local { socket::unix_peer(connection) } else { crate::net::tcp::loopback_peer(connection) };
    program.and_then(scheduler::linux_child_ipc).is_some()
}
