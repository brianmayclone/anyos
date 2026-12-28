//! Addresses of UDP sockets. An IPv6 socket also takes IPv4 addresses, plain
//! or mapped (::ffff:a.b.c.d). glibc relies on that and on `AF_UNSPEC` when it
//! sorts the addresses of a host: it connects one socket to each of them.
use super::*;

pub(super) const AF_UNSPEC: u64 = 0;

pub(super) fn address_family(ptr: u64, len: u64) -> Result<u64, i32> {
    if len < 2 {
        return Err(EINVAL);
    }
    if ptr == 0 || !handlers::helpers::is_user_range_accessible(ptr, 2) {
        return Err(EFAULT);
    }
    Ok(unsafe { (ptr as *const u16).read_unaligned() } as u64)
}

/// Dissolve the connection. The socket keeps its port.
pub(super) fn disconnect(id: u32) -> bool {
    let Some(index) = socket_index(id) else { return false };
    let mut table = LINUX_SOCKETS.lock();
    if !table[index].in_use {
        return false;
    }
    match &mut table[index].state {
        LinuxSocketState::Udp { remote_ip, remote_port, connected, .. } => {
            (*remote_ip, *remote_port, *connected) = ([0; 4], 0, false);
        }
        LinuxSocketState::UdpV6 { remote_ip, remote_port, connected, .. } => {
            (*remote_ip, *remote_port, *connected) = ([0; 16], 0, false);
        }
        _ => {}
    }
    true
}

/// The given address, or the one the socket is connected to.
pub(super) fn destination_v6(entry: &LinuxSocketEntry, ptr: u64, len: u64) -> Result<(Ipv6Addr, u16), i32> {
    if ptr == 0 {
        return match entry.state {
            LinuxSocketState::UdpV6 { remote_ip, remote_port, connected: true, .. } => {
                Ok((Ipv6Addr(remote_ip), remote_port))
            }
            _ => Err(ENOTCONN),
        };
    }
    if address_family(ptr, len)? == AF_INET {
        if entry.v6only {
            return Err(EAFNOSUPPORT);
        }
        return read_sockaddr_in(ptr, len).map(|(ip, port)| (ipv4_mapped_v6(ip), port));
    }
    let (ip, port) = read_sockaddr_in6(ptr, len)?;
    if entry.v6only && dual_stack::embedded(ip).is_some() {
        return Err(ENETUNREACH);
    }
    Ok((ip, port))
}

pub(super) fn has_route_v6(ip: Ipv6Addr, port: u16) -> bool {
    if crate::task::confinement::current().is_some() {
        let cfg = crate::net::namespace::current().config();
        if cfg.stays_here_v6(ip) && !cfg.is_name_server_v6(ip, port) {
            return false;
        }
    }
    if let Some(ip) = dual_stack::embedded(ip) {
        return udp_has_route(ip, port);
    }
    let stack = crate::net::namespace::current();
    if ip.is_loopback() {
        return stack.loopback_up();
    }
    let cfg = stack.config();
    if ip.is_link_local() || ip.is_multicast() {
        return !cfg.ipv6_link_local.is_unspecified();
    }
    !cfg.ipv6_addr.is_unspecified() && (cfg.is_local_v6(ip) || !cfg.ipv6_gateway.is_unspecified())
}

pub(super) fn send_v6(ip: Ipv6Addr, from: u16, to: u16, data: &[u8]) -> bool {
    match dual_stack::embedded(ip) {
        Some(ip) => crate::net::udp::send(ip, from, to, data),
        None => crate::net::udp::send_v6(ip, from, to, data),
    }
}

fn source_for(remote: Ipv4Addr) -> Ipv4Addr {
    if remote.0[0] == 127 { Ipv4Addr([127, 0, 0, 1]) } else { crate::net::namespace::current().config().ip }
}

/// The local address that a socket shows, which depends on its peer.
pub(super) fn source(state: LinuxSocketState) -> Ipv4Addr {
    match state {
        LinuxSocketState::Udp { remote_ip, connected: true, .. } => source_for(Ipv4Addr(remote_ip)),
        _ => crate::net::namespace::current().config().ip,
    }
}

pub(super) fn source_v6(state: LinuxSocketState) -> Ipv6Addr {
    let cfg = crate::net::namespace::current().config();
    if let LinuxSocketState::UdpV6 { remote_ip, connected: true, .. } = state {
        let remote = Ipv6Addr(remote_ip);
        if let Some(ip) = dual_stack::embedded(remote) {
            return ipv4_mapped_v6(source_for(ip));
        }
        if remote.is_loopback() {
            return Ipv6Addr::LOOPBACK;
        }
        if remote.is_link_local() || remote.is_multicast() {
            return cfg.ipv6_link_local;
        }
    }
    if cfg.ipv6_addr.is_unspecified() { cfg.ipv6_link_local } else { cfg.ipv6_addr }
}
