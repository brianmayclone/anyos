//! Empty IPv4 header options for Linux Internet sockets.
use super::*;

pub(super) const IP_OPTIONS: u64 = 4;

// LXE sends no optional IPv4 header bytes. A dual-stack socket can
// also be queried at the IPv4 level, even before it has a peer.
fn ip_options_socket(id: u32) -> Result<(), i32> {
    let entry = socket_entry(id).ok_or(EBADF)?;
    match entry.kind {
        LinuxSocketKind::InetStream | LinuxSocketKind::InetDatagram
        | LinuxSocketKind::Inet6Stream | LinuxSocketKind::Inet6Datagram => Ok(()),
        _ => Err(EOPNOTSUPP),
    }
}

pub(super) fn clear(id: u32, optlen: u64) -> u64 {
    if let Err(errno) = ip_options_socket(id) {
        return linux_err(errno);
    }
    // Clearing is a no-op. Do not claim to transmit nonempty options.
    if optlen == 0 { 0 } else { linux_err(ENOPROTOOPT) }
}

pub(super) fn read(id: u32, optlen: u64) -> u64 {
    if let Err(errno) = ip_options_socket(id) {
        return linux_err(errno);
    }
    // IP_OPTIONS is a byte string. With no bytes to copy, optval
    // may even be null. Only the four-byte socklen_t is written.
    if handlers::helpers::copy_to_user_bytes(optlen, &0u32.to_ne_bytes(), 4) {
        0
    } else {
        linux_err(EFAULT)
    }
}
