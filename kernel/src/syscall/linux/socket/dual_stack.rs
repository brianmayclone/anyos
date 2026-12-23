//! IPv6 sockets also carry IPv4, with addresses such as ::ffff:127.0.0.1,
//! unless the program sets IPV6_V6ONLY.
use super::*;

pub(super) const IPPROTO_IPV6: u64 = 41;
pub(super) const IPV6_V6ONLY: u64 = 26;

/// The IPv4 address in an IPv4-mapped IPv6 address.
pub(super) fn embedded(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let mapped = ip.0[..10] == [0; 10] && ip.0[10..12] == [0xff; 2];
    mapped.then(|| Ipv4Addr([ip.0[12], ip.0[13], ip.0[14], ip.0[15]]))
}

pub(super) fn is_v6(kind: LinuxSocketKind) -> bool {
    matches!(kind, LinuxSocketKind::Inet6Stream | LinuxSocketKind::Inet6Datagram)
}

/// Whether a socket at this address takes IPv4 and IPv6 connections.
pub(super) fn families(address: IpAddr, v6only: bool) -> [bool; 2] {
    match address {
        IpAddr::V4(_) => [true, false],
        IpAddr::V6(ip) => [ip.is_unspecified() && !v6only, true],
    }
}

/// Whether a bound socket could receive connections meant for this address.
pub(super) fn overlap((address, v6only): (IpAddr, bool), other: &LinuxSocketEntry) -> bool {
    let (LinuxSocketState::TcpBound { address: bound, .. } | LinuxSocketState::TcpListener { address: bound, .. }) =
        other.state
    else {
        return false;
    };
    let (a, b) = (families(address, v6only), families(bound, other.v6only));
    (0..2).any(|i| a[i] && b[i]) && (address.is_unspecified() || bound.is_unspecified() || address == bound)
}

pub(super) fn configure(id: u32, ptr: u64, len: u64) -> Result<u64, i32> {
    if len < 4 {
        return Err(EINVAL);
    }
    let value = handlers::helpers::copy_user_bytes(ptr, 4, 4).ok_or(EFAULT)?;
    let index = socket_index(id).ok_or(EBADF)?;
    let mut table = LINUX_SOCKETS.lock();
    let entry = &mut table[index];
    if !is_v6(entry.kind) {
        return Err(ENOPROTOOPT);
    }
    // The choice is final once the socket has an address.
    if !matches!(entry.state, LinuxSocketState::New | LinuxSocketState::UdpV6 { local_port: 0, .. }) {
        return Err(EINVAL);
    }
    entry.v6only = value != [0; 4];
    Ok(0)
}
