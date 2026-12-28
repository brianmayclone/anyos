use super::*;
pub(super) mod unix;
mod unix_dgram;
mod blocking;
mod datagram;
mod datagram_options;
mod own;
mod dual_stack;
mod message;
mod ipv4_errors;
pub(super) mod proc_net;
mod rights;
use blocking::Side;
use message::Message;
mod route;
mod uevent;
pub(crate) use rights::Rights;
use crate::ipc::anon_pipe;
use crate::fs::fd_table::FdKind;
use crate::net::tcp::stream;
use crate::net::types::{IpAddr, Ipv4Addr, Ipv6Addr};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Bound for all Linux programs together. The table grows in steps.
const MAX_LINUX_SOCKETS: usize = 4096;
const SOCKET_STEP: usize = 256;

const AF_UNIX: u64 = 1;
const AF_INET: u64 = 2;
const AF_INET6: u64 = 10;

const SOCK_TYPE_MASK: u64 = 0xF;
const SOCK_STREAM: u64 = 1;
const SOCK_SEQPACKET: u64 = 5;
const SOCK_DGRAM: u64 = 2;
const SOCK_RAW: u64 = 3;
const SOCK_NONBLOCK: u64 = 0x800;
const SOCK_CLOEXEC: u64 = 0x80000;

const IPPROTO_TCP: u64 = 6;
const TCP_NODELAY: u64 = 1;
const TCP_KEEPIDLE: u64 = 4;
const TCP_KEEPINTVL: u64 = 5;
const TCP_KEEPCNT: u64 = 6;
const TCP_USER_TIMEOUT: u64 = 18;
const SO_KEEPALIVE: u64 = 9;
const ENOPROTOOPT: i32 = 92;
static NEXT_STREAM_KEY: AtomicU64 = AtomicU64::new(1);
const IPPROTO_UDP: u64 = 17;

const SOL_SOCKET: u64 = 1;
const SO_TYPE: u64 = 3;
const SO_ERROR: u64 = 4;
const SO_REUSEADDR: u64 = 2;
const SO_SNDBUF: u64 = 7;
const SO_RCVBUF: u64 = 8;
const MSG_DONTWAIT: u64 = 0x40;
const MSG_NOSIGNAL: u64 = 0x4000;
const SO_PASSCRED: u64 = 16;
const SO_PEERCRED: u64 = 17;
const SO_RCVTIMEO: u64 = 20;
const SO_SNDTIMEO: u64 = 21;
// Keep TCP receive scratch space out of the kernel heap. Linux guests and apt
// often perform large reads; returning a partial read is valid and avoids
// making transient copy buffers look like leaked TCP data in RAM accounting.
const TCP_RECV_COPY_CHUNK: usize = 64 * 1024;

const ENETUNREACH: i32 = 101;
const EHOSTUNREACH: i32 = 113;
const EADDRINUSE: i32 = 98;

/// Mirror the IPv4 stack's direct destinations. With no default gateway
/// an off-link datagram cannot be queued. Reporting EAGAIN after waiting
/// for an ARP reply from 0.0.0.0 leaves nonblocking resolvers retrying
/// indefinitely because the same socket polls writable.
/// All ways to a destination ask this or `datagram::has_route_v6`. Confined
/// programs get no way to this computer: services that trust their own
/// computer, such as displays of Linux programs, listen there. The exceptions
/// are the name service that this computer is set to use, and `own::listener`.
fn udp_has_route(dst: Ipv4Addr, port: u16) -> bool {
    if crate::task::confinement::current().is_some() {
        let cfg = crate::net::namespace::current().config();
        if (cfg.stays_here(dst) || crate::net::links::own(dst)) && !cfg.is_name_server(dst, port) {
            return false;
        }
    }
    if dst.0[0] == 127 { return crate::net::namespace::current().loopback_up(); }
    if dst == Ipv4Addr::BROADCAST || dst.is_multicast() {
        return true;
    }
    let cfg = crate::net::namespace::current().config();
    cfg.gateway != Ipv4Addr::ZERO || (cfg.ip != Ipv4Addr::ZERO && cfg.is_local(dst))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LinuxSocketKind {
    Empty,
    UnixStream,
    UnixSeqpacket,
    UnixDatagram,
    Route,
    InetStream,
    InetDatagram,
    Inet6Stream,
    Inet6Datagram,
}

#[derive(Clone, Copy)]
enum LinuxSocketState {
    Echo { id: u16, peer: Option<Ipv4Addr> },
    Route(route::Route),
    UnixBound { token: u32 },
    UnixDatagram(unix_dgram::Datagram),
    UnixPair { rx: u32, tx: u32, packet: bool, peer: unix::Peer },
    Empty,
    New,
    TcpBound {
        address: IpAddr,
        local_port: u16,
    },
    TcpListener {
        address: IpAddr,
        listener_id: u32,
        local_port: u16,
    },
    TcpConnecting {
        tcp_id: u32,
        remote_ip: [u8; 4],
        remote_port: u16,
    },
    TcpConnectingV6 {
        tcp_id: u32,
        remote_ip: [u8; 16],
        remote_port: u16,
    },
    TcpConnected {
        tcp_id: u32,
        remote_ip: [u8; 4],
        remote_port: u16,
    },
    TcpConnectedV6 {
        tcp_id: u32,
        remote_ip: [u8; 16],
        remote_port: u16,
    },
    TcpConnectFailed {
        errno: i32,
    },
    Udp {
        local_port: u16,
        remote_ip: [u8; 4],
        remote_port: u16,
        connected: bool,
    },
    UdpV6 {
        local_port: u16,
        remote_ip: [u8; 16],
        remote_port: u16,
        connected: bool,
    },
}

#[derive(Clone, Copy)]
struct LinuxSocketEntry {
    in_use: bool,
    refs: u16,
    owner_uid: u16,
    mode: u16,
    network: u32,
    passcred: bool,
    exclusive_address: bool,
    v6only: bool,
    stream_key: u64,
    tcp_options: stream::Options,
    datagram_options: datagram_options::Options,
    errors: ipv4_errors::Queue,
    /// SO_RCVTIMEO and SO_SNDTIMEO in milliseconds, 0 without a limit.
    timeouts: [u32; 2],
    kind: LinuxSocketKind,
    protocol: u16,
    state: LinuxSocketState,
}

impl LinuxSocketEntry {
    const EMPTY: Self = Self {
        in_use: false,
        refs: 0,
        owner_uid: 0,
        mode: 0,
        network: 0,
        passcred: false,
        exclusive_address: false,
        v6only: false,
        stream_key: 0,
        tcp_options: stream::Options::DEFAULT,
        datagram_options: datagram_options::Options::DEFAULT,
        errors: ipv4_errors::Queue::EMPTY,
        timeouts: [0; 2],
        kind: LinuxSocketKind::Empty,
        protocol: 0,
        state: LinuxSocketState::Empty,
    };
}

/// Never shrinks, so that an index below `SOCKET_SLOTS` stays valid.
struct SocketTable {
    entries: Vec<LinuxSocketEntry>,
    /// Every entry before this one is in use.
    free: usize,
}

impl core::ops::Deref for SocketTable {
    type Target = [LinuxSocketEntry];
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl core::ops::DerefMut for SocketTable {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.entries
    }
}

static LINUX_SOCKETS: Spinlock<SocketTable> =
    Spinlock::new(SocketTable { entries: Vec::new(), free: 0 });
static SOCKET_SLOTS: AtomicUsize = AtomicUsize::new(0);

/// Add free entries to a table that had `len` of them and was full.
fn grow_socket_table(len: usize) -> bool {
    let size = (len + SOCKET_STEP).min(MAX_LINUX_SOCKETS);
    // Allocate and release memory without the lock.
    let mut entries = Vec::new();
    if size <= len || entries.try_reserve_exact(size).is_err() {
        return false;
    }
    let mut table = LINUX_SOCKETS.lock();
    if table.len() == len {
        entries.extend_from_slice(&table);
        entries.resize(size, LinuxSocketEntry::EMPTY);
        core::mem::swap(&mut table.entries, &mut entries);
        SOCKET_SLOTS.store(size, Ordering::Release);
    }
    drop(table);
    true
}

pub(super) fn linux_socket(domain: u64, type_: u64, protocol: u64) -> u64 {
    let sock_type = type_ & SOCK_TYPE_MASK;
    // Permission precedes protocol selection. No raw IP or packet
    // endpoints are provided by this stack, even with CAP_NET_RAW.
    if ((matches!(domain, AF_INET | AF_INET6) && sock_type == 3) || domain == 17)
        && !crate::task::scheduler::linux_capable(crate::task::linux_identity::CAP_NET_RAW)
    {
        return linux_err(EPERM);
    }
    if (domain, sock_type, protocol) == (AF_INET, SOCK_DGRAM, 1) {
        let stack = crate::net::namespace::current();
        let Some(id) = stack.open_echo(current_linux_id(false)) else { return linux_err(EACCES); };
        let Some(socket) = socket_alloc(LinuxSocketKind::InetDatagram, 1) else {
            stack.close_echo(id);
            return linux_err(ENOMEM);
        };
        socket_set_state(socket, LinuxSocketState::Echo { id, peer: None });
        return publish_socket(socket, type_);
    }
    let kind = match (domain, sock_type) {
        (AF_INET, SOCK_STREAM) if protocol == 0 || protocol == IPPROTO_TCP => {
            LinuxSocketKind::InetStream
        }
        (AF_INET, SOCK_DGRAM) if protocol == 0 || protocol == IPPROTO_UDP => {
            LinuxSocketKind::InetDatagram
        }
        (AF_INET, _) => return linux_err(EPROTONOSUPPORT),
        (AF_INET6, SOCK_STREAM) if protocol == 0 || protocol == IPPROTO_TCP => {
            LinuxSocketKind::Inet6Stream
        }
        (AF_INET6, SOCK_DGRAM) if protocol == 0 || protocol == IPPROTO_UDP => {
            LinuxSocketKind::Inet6Datagram
        }
        (AF_INET6, _) => return linux_err(EPROTONOSUPPORT),
        (route::AF_NETLINK, SOCK_DGRAM | 3) if protocol == 0 || protocol == route::AUDIT as u64 => LinuxSocketKind::Route,
        #[cfg(target_arch = "x86_64")]
        (route::AF_NETLINK, SOCK_DGRAM | 3) if protocol == uevent::PROTOCOL as u64 && netns::current_id() == 0 => LinuxSocketKind::Route,
        (AF_UNIX, SOCK_STREAM) if protocol == 0 => LinuxSocketKind::UnixStream,
        (AF_UNIX, SOCK_SEQPACKET) if protocol == 0 => LinuxSocketKind::UnixSeqpacket,
        (AF_UNIX, _) if protocol != 0 => return linux_err(EPROTONOSUPPORT),
        (AF_UNIX, SOCK_DGRAM | SOCK_RAW) => LinuxSocketKind::UnixDatagram, // Linux knows no difference.
        (AF_UNIX, _) => return linux_err(ESOCKTNOSUPPORT),
        _ => return linux_err(EAFNOSUPPORT),
    };

    let socket_id = match socket_alloc(kind, protocol as u16) {
        Some(id) => id,
        None => return linux_err(ENOMEM),
    };
    if kind == LinuxSocketKind::UnixDatagram {
        let Some(own) = unix_dgram::Datagram::new() else {
            socket_decref(socket_id);
            return linux_err(ENOMEM);
        };
        socket_set_state(socket_id, LinuxSocketState::UnixDatagram(own));
    }
    if kind == LinuxSocketKind::Route {
        let mut route = route::Route::default();
        route.raw = sock_type == SOCK_RAW;
        socket_set_state(socket_id, LinuxSocketState::Route(route));
    }

    publish_socket(socket_id, type_)
}

fn publish_socket(socket_id: u32, flags: u64) -> u64 {
    let descriptor_flags = crate::fs::fd_table::FdFlags {
        cloexec: flags & SOCK_CLOEXEC != 0,
        nonblock: flags & SOCK_NONBLOCK != 0,
    };
    let kind = FdKind::LinuxSocket { socket_id };
    match crate::task::scheduler::current_fd_alloc_flags(kind, descriptor_flags) {
        Some(fd) => fd as u64,
        None => {
            socket_decref(socket_id);
            linux_err(24) // EMFILE
        }
    }
}

pub(super) fn linux_connect(fd: u32, addr_ptr: u64, addr_len: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };

    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    if let LinuxSocketState::Echo { id, .. } = entry.state {
        let (ip, _) = match read_sockaddr_in(addr_ptr, addr_len) {
            Ok(v) => v,
            Err(e) => return linux_err(e),
        };
        if ip.0[0] != 127 || !udp_has_route(ip, 0) { return linux_err(ENETUNREACH); }
        return if socket_set_state(socket_id, LinuxSocketState::Echo { id, peer: Some(ip) }) {
            0
        } else { linux_err(EBADF) };
    }
    match entry.kind {
        LinuxSocketKind::InetStream => {
            let (remote_ip, remote_port) = match read_sockaddr_in(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            connect_v4(fd, socket_id, &entry, remote_ip, remote_port)
        }
        LinuxSocketKind::Inet6Stream => {
            let (remote_ip, remote_port) = match read_sockaddr_in6(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if let Some(ip) = dual_stack::embedded(remote_ip) {
                if entry.v6only { return linux_err(ENETUNREACH); }
                return connect_v4(fd, socket_id, &entry, ip, remote_port);
            }
            match entry.state {
                LinuxSocketState::TcpConnected { .. } | LinuxSocketState::TcpConnectedV6 { .. } => return linux_err(EISCONN),
                LinuxSocketState::TcpConnectingV6 { .. } => return blocking::connect_again(socket_id, &entry, fd_nonblock(fd)),
                LinuxSocketState::TcpConnectFailed { errno } if errno != 0 => {
                    let _ = socket_set_state(socket_id, blocking::TOLD);
                    return linux_err(errno);
                }
                _ => {}
            }

            let own = if datagram::has_route_v6(remote_ip, remote_port) { None } else {
                match own::listener(IpAddr::V6(remote_ip)) { None => return linux_err(ENETUNREACH), own => own }
            };
            let tcp_id = crate::net::tcp::connect::connect_start_v6_for_stream(
                remote_ip, remote_port, entry.stream_key, own,
            );
            let state = LinuxSocketState::TcpConnectingV6 { tcp_id, remote_ip: remote_ip.0, remote_port };
            blocking::connect_started(socket_id, &entry, fd_nonblock(fd), tcp_id, state)
        }
        LinuxSocketKind::InetDatagram | LinuxSocketKind::Inet6Datagram
            if datagram::address_family(addr_ptr, addr_len) == Ok(datagram::AF_UNSPEC) =>
        {
            if datagram::disconnect(socket_id) { 0 } else { linux_err(EBADF) }
        }
        LinuxSocketKind::InetDatagram => {
            let (remote_ip, remote_port) = match read_sockaddr_in(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !udp_has_route(remote_ip, remote_port) {
                return linux_err(ENETUNREACH);
            }
            if ensure_udp_bound(socket_id).is_err() {
                return linux_err(ENOMEM);
            }
            if !socket_update_udp_remote(socket_id, remote_ip, remote_port) {
                return linux_err(EBADF);
            }
            0
        }
        LinuxSocketKind::Inet6Datagram => {
            let (remote_ip, remote_port) = match datagram::destination_v6(&entry, addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !datagram::has_route_v6(remote_ip, remote_port) {
                return linux_err(ENETUNREACH);
            }
            if ensure_udp_bound(socket_id).is_err() {
                return linux_err(ENOMEM);
            }
            if !socket_update_udp_remote_v6(socket_id, remote_ip, remote_port) {
                return linux_err(EBADF);
            }
            0
        }
        LinuxSocketKind::UnixStream | LinuxSocketKind::UnixSeqpacket => unix::connect(socket_id, addr_ptr, addr_len),
        LinuxSocketKind::UnixDatagram => unix_dgram::connect(socket_id, addr_ptr, addr_len),
        LinuxSocketKind::Route => linux_err(EOPNOTSUPP),
        LinuxSocketKind::Empty => linux_err(EBADF),
    }
}

/// Also for an IPv6 socket that connects to an IPv4 address.
fn connect_v4(fd: u32, socket_id: u32, entry: &LinuxSocketEntry, remote_ip: Ipv4Addr, remote_port: u16) -> u64 {
    match entry.state {
        LinuxSocketState::TcpConnected { .. } => return linux_err(EISCONN),
        LinuxSocketState::TcpConnecting { .. } => return blocking::connect_again(socket_id, entry, fd_nonblock(fd)),
        LinuxSocketState::TcpConnectFailed { errno } if errno != 0 => {
            let _ = socket_set_state(socket_id, blocking::TOLD);
            return linux_err(errno);
        }
        _ => {}
    }

    let own = if udp_has_route(remote_ip, remote_port) { None } else {
        match own::listener(IpAddr::V4(remote_ip)) { None => return linux_err(ENETUNREACH), own => own }
    };
    let tcp_id = crate::net::tcp::connect::connect_start_for_stream(remote_ip, remote_port, entry.stream_key, own);
    let state = LinuxSocketState::TcpConnecting { tcp_id, remote_ip: remote_ip.0, remote_port };
    blocking::connect_started(socket_id, entry, fd_nonblock(fd), tcp_id, state)
}

// bind(port=0) allocates immediately: programs pass getsockname() to
// child processes before accepting the first local connection.
fn bind_tcp(socket_id: u32, address: IpAddr, requested: u16) -> u64 {
    let Some(index) = socket_index(socket_id) else {
        return linux_err(EBADF);
    };
    for _ in 0..=MAX_LINUX_SOCKETS {
        let port = if requested == 0 {
            let Some(port) = crate::net::tcp::connect::available_port() else {
                break;
            };
            port
        } else {
            requested
        };
        let mut table = LINUX_SOCKETS.lock();
        if !table[index].in_use {
            return linux_err(EBADF);
        }
        if !matches!(table[index].state, LinuxSocketState::New | LinuxSocketState::TcpConnectFailed { errno: 0 }) {
            return linux_err(EINVAL);
        }
        // An explicitly shared bind can overlap another unlistened bind
        // owned by the same user. Never replace a live listener, share an
        // ephemeral allocation or relax a socket that did not opt in.
        let current = &table[index];
        if table.iter().any(|s| s.in_use && s.network == current.network && match s.state {
            _ if !dual_stack::overlap((address, current.v6only), s) => false,
            LinuxSocketState::TcpBound { local_port, .. } => local_port == port &&
                !(requested != 0 && current.tcp_options.reuse_address &&
                  s.tcp_options.reuse_address && s.owner_uid == current.owner_uid),
            LinuxSocketState::TcpListener { local_port, .. } => local_port == port,
            _ => false,
        }) {
            if requested != 0 { break; }
            continue;
        }
        table[index].state = LinuxSocketState::TcpBound {
            address,
            local_port: port,
        };
        return 0;
    }
    linux_err(EADDRINUSE)
}

fn may_bind_port(port: u16) -> bool {
    !(1..1024).contains(&port)
        || crate::task::scheduler::linux_capable(crate::task::linux_identity::CAP_NET_BIND_SERVICE)
}

pub(super) fn linux_bind(fd: u32, addr_ptr: u64, addr_len: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    if matches!(entry.state, LinuxSocketState::Echo { .. }) { return linux_err(EOPNOTSUPP); }
    match entry.kind {
        LinuxSocketKind::InetStream => {
            let (ip, port) = match read_sockaddr_in(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !may_bind_port(port) {
                return linux_err(EACCES);
            }
            if entry.network != 0 && ip.0[0] != 127 && ip != Ipv4Addr::ZERO {
                return linux_err(99); // EADDRNOTAVAIL
            }
            bind_tcp(socket_id, IpAddr::V4(ip), port)
        }
        LinuxSocketKind::Inet6Stream => {
            let (ip, port) = match read_sockaddr_in6(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !may_bind_port(port) {
                return linux_err(EACCES);
            }
            if let Some(ip) = dual_stack::embedded(ip) {
                if entry.v6only { return linux_err(EINVAL); }
                if entry.network != 0 && ip.0[0] != 127 && ip != Ipv4Addr::ZERO {
                    return linux_err(99); // EADDRNOTAVAIL
                }
                return bind_tcp(socket_id, IpAddr::V4(ip), port);
            }
            if entry.network != 0 && !ip.is_unspecified() && ip != Ipv6Addr::LOOPBACK {
                return linux_err(99); // EADDRNOTAVAIL
            }
            bind_tcp(socket_id, IpAddr::V6(ip), port)
        }
        LinuxSocketKind::InetDatagram => {
            let (ip, port) = match read_sockaddr_in(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !may_bind_port(port) {
                return linux_err(EACCES);
            }
            if entry.network != 0 && ip.0[0] != 127 && ip != Ipv4Addr::ZERO {
                return linux_err(99); // EADDRNOTAVAIL
            }
            let port = if port == 0 {
                let Some(port) = crate::net::udp::bind_ephemeral() else { return linux_err(EADDRINUSE) };
                port
            } else if crate::net::udp::bind_with_tid(port, 0) {
                port
            } else {
                return linux_err(EADDRINUSE);
            };
            if !socket_set_state(
                socket_id,
                LinuxSocketState::Udp {
                    local_port: port,
                    remote_ip: [0; 4],
                    remote_port: 0,
                    connected: false,
                },
            ) {
                crate::net::udp::unbind(port);
                return linux_err(EBADF);
            }
            0
        }
        LinuxSocketKind::Inet6Datagram => {
            let (ip, port) = match read_sockaddr_in6(addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !may_bind_port(port) {
                return linux_err(EACCES);
            }
            if entry.network != 0 && !ip.is_unspecified() && ip != Ipv6Addr::LOOPBACK {
                return linux_err(99); // EADDRNOTAVAIL
            }
            let port = if port == 0 {
                let Some(port) = crate::net::udp::bind_ephemeral() else { return linux_err(EADDRINUSE) };
                port
            } else if crate::net::udp::bind_with_tid(port, 0) {
                port
            } else {
                return linux_err(EADDRINUSE);
            };
            if !socket_set_state(
                socket_id,
                LinuxSocketState::UdpV6 {
                    local_port: port,
                    remote_ip: [0; 16],
                    remote_port: 0,
                    connected: false,
                },
            ) {
                crate::net::udp::unbind(port);
                return linux_err(EBADF);
            }
            0
        }
        LinuxSocketKind::UnixStream | LinuxSocketKind::UnixSeqpacket | LinuxSocketKind::UnixDatagram => unix::bind(socket_id, addr_ptr, addr_len, None),
        LinuxSocketKind::Route => route::bind(socket_id, addr_ptr, addr_len),
        LinuxSocketKind::Empty => linux_err(EBADF),
    }
}

pub(super) fn linux_listen(fd: u32, backlog: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    let (local_port, address) = match entry.state {
        LinuxSocketState::UnixBound { token } => return unix::listen(token, backlog),
        LinuxSocketState::UnixDatagram(_) => return linux_err(EOPNOTSUPP),
        LinuxSocketState::TcpBound {
            local_port,
            address,
        } => (local_port, address),
        LinuxSocketState::TcpListener { .. } => return 0,
        _ => return linux_err(EINVAL),
    };
    let listener_id = crate::net::tcp::connect::listen_on(
        local_port,
        backlog.min(16) as u16,
        (!address.is_unspecified()).then_some(address),
        dual_stack::families(address, entry.v6only),
    );
    if listener_id == u32::MAX {
        return linux_err(EADDRINUSE);
    }
    if socket_set_state(
        socket_id,
        LinuxSocketState::TcpListener {
            address,
            listener_id,
            local_port,
        },
    ) {
        0
    } else {
        crate::net::tcp::close_listener(listener_id);
        linux_err(EBADF)
    }
}

/// Copy the truncated address but always return its full length.
fn copy_sockaddr(ptr: u64, lenp: u64, address: &[u8]) -> Result<(), i32> {
    if !handlers::helpers::is_user_range_writable(lenp, 4) {
        return Err(EFAULT);
    }
    let len = unsafe { core::ptr::read_unaligned(lenp as *const i32) };
    if len < 0 { return Err(EINVAL); }
    let count = address.len().min(len as usize);
    if count > 0 && !handlers::helpers::copy_to_user_bytes(ptr, &address[..count], count) {
        return Err(EFAULT);
    }
    if !handlers::helpers::copy_to_user_bytes(lenp, &(address.len() as u32).to_ne_bytes(), 4) {
        return Err(EFAULT);
    }
    Ok(())
}

/// The accepted description stays private until both output writes succeed.
fn publish_accepted(socket_id: u32, flags: u64, ptr: u64, lenp: u64, address: &[u8]) -> u64 {
    if ptr != 0 {
        if let Err(errno) = copy_sockaddr(ptr, lenp, address) {
            socket_decref(socket_id);
            return linux_err(errno);
        }
    }
    publish_socket(socket_id, flags)
}

pub(super) fn linux_accept4(fd: u32, addr_ptr: u64, addrlen_ptr: u64, flags: u64) -> u64 {
    if flags & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return linux_err(EINVAL);
    }
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    let listener_id = match entry.state {
        LinuxSocketState::UnixBound { token } => return unix::accept(fd, token, addr_ptr, addrlen_ptr, flags),
        LinuxSocketState::TcpListener { listener_id, .. } => listener_id,
        _ => return linux_err(EINVAL),
    };
    let v6 = entry.kind == LinuxSocketKind::Inet6Stream;
    let nonblock = fd_nonblock(fd);
    use crate::net::tcp::{self, connect::listener_readiness};
    // An IPv6 listener also takes IPv4 connections, with addresses in IPv6 form.
    let families: &[bool] = if v6 { &[false, true] } else { &[false] };
    let live = || listener_readiness(listener_id, v6).is_some();
    let ready = || families.iter().any(|&v6| listener_readiness(listener_id, v6).is_some_and(|(ready, _)| ready));
    let (id, tcp_id, address) = loop {
        if let Err(errno) = blocking::wait(socket_id, &entry, Side::Receive, nonblock, || ready() || !live()) {
            return linux_err(errno);
        }
        let (tcp_id, ip, port) = tcp::accept(listener_id, 0);
        if tcp_id != u32::MAX {
            let id = socket_alloc_connected_tcp(tcp_id, ip, port, entry.tcp_options, entry.kind);
            break (id, tcp_id, if v6 {
                sockaddr_in6(ipv4_mapped_v6(ip), port).to_vec()
            } else {
                sockaddr_in(ip, port).to_vec()
            });
        }
        if v6 {
            let (tcp_id, ip, port) = tcp::accept_v6(listener_id, 0);
            if tcp_id != u32::MAX {
                let id = socket_alloc_connected_tcp_v6(tcp_id, ip, port, entry.tcp_options);
                break (id, tcp_id, sockaddr_in6(ip, port).to_vec());
            }
        }
        // Another thread may accept the connection first. Then wait for the next.
        if !live() {
            return linux_err(EINVAL);
        }
    };
    let Some(id) = id else {
        tcp::close(tcp_id);
        return linux_err(ENOMEM);
    };
    publish_accepted(id, flags, addr_ptr, addrlen_ptr, &address)
}

fn udp4_destination(id: u32, name: u64, namelen: u64) -> Result<(Ipv4Addr, u16), i32> {
    if name != 0 {
        return read_sockaddr_in(name, namelen);
    }
    match socket_entry(id).ok_or(EBADF)?.state {
        LinuxSocketState::Udp { remote_ip, remote_port, connected: true, .. } => {
            Ok((Ipv4Addr(remote_ip), remote_port))
        }
        _ => Err(ENOTCONN),
    }
}

/// Unlike other user data, a datagram may be empty.
fn datagram_bytes(ptr: u64, len: usize, max: usize) -> Option<Vec<u8>> {
    if len == 0 { Some(Vec::new()) } else { handlers::helpers::copy_user_bytes(ptr, len, max) }
}

pub(super) fn linux_sendto(
    fd: u32,
    buf_ptr: u64,
    len: u64,
    flags: u64,
    addr_ptr: u64,
    addr_len: u64,
) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    if let Err(errno) = blocking::connected(socket_id, Side::Send, fd_nonblock(fd) || flags & 0x40 != 0) {
        return linux_err(errno);
    }
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    match entry.state {
        LinuxSocketState::Echo { id, peer } => {
            let dst = if addr_ptr == 0 {
                let Some(ip) = peer else { return linux_err(ENOTCONN); };
                ip
            } else {
                match read_sockaddr_in(addr_ptr, addr_len) {
                    Ok((ip, _)) => ip,
                    Err(e) => return linux_err(e),
                }
            };
            if dst.0[0] != 127 || !udp_has_route(dst, 0) { return linux_err(ENETUNREACH); }
            if !(8..=1480).contains(&len) { return linux_err(EINVAL); }
            let Some(mut bytes) = handlers::helpers::copy_user_bytes(buf_ptr, len as usize, 1480) else {
                return linux_err(EFAULT);
            };
            if !crate::net::namespace::current().send_echo(id, dst, &mut bytes) {
                return linux_err(EINVAL);
            }
            len
        }
        LinuxSocketState::Route(_) if entry.protocol == uevent::PROTOCOL => linux_err(EOPNOTSUPP),
        LinuxSocketState::Route(_) => route::send(socket_id, buf_ptr, len, addr_ptr, addr_len),
        LinuxSocketState::UnixDatagram(own) => {
            let nonblock = fd_nonblock(fd) || flags & MSG_DONTWAIT != 0;
            own.send(socket_id, &entry, Payload::User(buf_ptr), len, (addr_ptr, addr_len), nonblock).unwrap_or_else(linux_err)
        }
        LinuxSocketState::UnixPair { tx, packet, .. } => {
            let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
            match blocking::limit_pair(socket_id, &entry, Side::Send, nonblock, tx) {
                Ok(()) => pair_send(tx, packet, buf_ptr, len, nonblock, flags),
                Err(errno) => linux_err(errno),
            }
        }
        LinuxSocketState::TcpConnected { .. } | LinuxSocketState::TcpConnectedV6 { .. } => {
            socket_write_flags(fd, buf_ptr, len, flags)
        }
        LinuxSocketState::Udp { .. } | LinuxSocketState::New => {
            let (remote_ip, remote_port) = match udp4_destination(socket_id, addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !udp_has_route(remote_ip, remote_port) {
                return linux_err(ENETUNREACH);
            }
            if len > ipv4_errors::MAX_PAYLOAD as u64 {
                return ipv4_errors::too_large(socket_id, remote_ip, remote_port);
            }
            let local_port = match ensure_udp_bound(socket_id) {
                Ok(port) => port,
                Err(errno) => return linux_err(errno),
            };
            let data = match datagram_bytes(buf_ptr, len as usize, ipv4_errors::MAX_PAYLOAD) {
                Some(data) => data,
                None => return linux_err(EFAULT),
            };
            match datagram_options::send(&entry, remote_ip, local_port, remote_port, &data) {
                Ok(()) => {
                    crate::task::scheduler::record_net_tx(data.len() as u64);
                    data.len() as u64
                }
                Err(errno) => linux_err(errno),
            }
        }
        LinuxSocketState::UdpV6 { .. } => {
            let (remote_ip, remote_port) = match datagram::destination_v6(&entry, addr_ptr, addr_len) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !datagram::has_route_v6(remote_ip, remote_port) {
                return linux_err(ENETUNREACH);
            }
            let local_port = match ensure_udp_bound(socket_id) {
                Ok(port) => port,
                Err(errno) => return linux_err(errno),
            };
            let copy_len = (len as usize).min(1452);
            let data = match datagram_bytes(buf_ptr, copy_len, 1452) {
                Some(data) => data,
                None => return linux_err(EFAULT),
            };
            if datagram::send_v6(remote_ip, local_port, remote_port, &data) {
                crate::task::scheduler::record_net_tx(data.len() as u64);
                data.len() as u64
            } else {
                linux_err(EAGAIN)
            }
        }
        _ => linux_err(ENOTCONN),
    }
}

pub(super) fn linux_recvfrom(
    fd: u32,
    buf_ptr: u64,
    len: u64,
    flags: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    if let Err(errno) = blocking::connected(socket_id, Side::Receive, fd_nonblock(fd) || flags & 0x40 != 0) {
        return linux_err(errno);
    }
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    if flags & ipv4_errors::MSG_ERRQUEUE != 0 && entry.kind == LinuxSocketKind::InetDatagram {
        return ipv4_errors::receive(socket_id, addr_ptr, addrlen_ptr, None).unwrap_or_else(linux_err);
    }
    match entry.state {
        LinuxSocketState::Echo { id, .. } => {
            let stack = crate::net::namespace::current();
            let (src, bytes) = loop {
                if let Some(reply) = stack.receive_echo(id, flags & 2 != 0) { break reply; }
                if fd_nonblock(fd) || flags & 0x40 != 0 { return linux_err(EAGAIN); }
                if !socket_entry(socket_id).is_some_and(|e| e.stream_key == entry.stream_key) {
                    return linux_err(EBADF);
                }
                crate::net::wait_for_poll_progress();
            };
            let n = bytes.len().min(len as usize);
            if n > 0 && !handlers::helpers::copy_to_user_bytes(buf_ptr, &bytes[..n], n) {
                return linux_err(EFAULT);
            }
            if addr_ptr != 0 {
                let result = write_sockaddr_in(addr_ptr, addrlen_ptr, src, 0);
                if result != 0 { return result; }
            }
            if flags & 0x20 != 0 { bytes.len() as u64 } else { n as u64 }
        }
        LinuxSocketState::Route(_) if entry.protocol == uevent::PROTOCOL => {
            uevent::recv(socket_id, buf_ptr, len, flags, addr_ptr, addrlen_ptr, None)
        }
        LinuxSocketState::Route(_) => route::recv(fd, socket_id, buf_ptr, len, flags, addr_ptr, addrlen_ptr, None),
        LinuxSocketState::UnixDatagram(own) => {
            let nonblock = fd_nonblock(fd) || flags & MSG_DONTWAIT != 0;
            own.receive(socket_id, &entry, buf_ptr, len, flags, nonblock, (addr_ptr, addrlen_ptr)).unwrap_or_else(linux_err)
        }
        LinuxSocketState::UnixPair { rx, .. } => {
            let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
            match blocking::limit_pair(socket_id, &entry, Side::Receive, nonblock, rx) {
                Ok(()) => pair_read(rx, buf_ptr, len, nonblock),
                Err(errno) => linux_err(errno),
            }
        }
        LinuxSocketState::TcpConnected { .. } | LinuxSocketState::TcpConnectedV6 { .. } => {
            socket_read_flags(fd, buf_ptr, len, flags)
        }
        LinuxSocketState::Udp { local_port, .. } if local_port != 0 => {
            if buf_ptr == 0 || len > u32::MAX as u64 {
                return linux_err(EFAULT);
            }
            // MSG_DONTWAIT is per receive and must not change O_NONBLOCK.
            let nonblock = flags & MSG_DONTWAIT != 0 || fd_nonblock(fd);
            let dgram = match blocking::udp_receive(socket_id, &entry, local_port, flags, nonblock) {
                Ok(dgram) => dgram,
                Err(errno) => return linux_err(errno),
            };
            let copy_len = dgram.data.len().min(len as usize);
            if copy_len != 0
                && !handlers::helpers::copy_to_user_bytes(
                    buf_ptr,
                    &dgram.data[..copy_len],
                    copy_len,
                )
            {
                return linux_err(EFAULT);
            }
            let src_ip = match dgram.src_ip {
                IpAddr::V4(ip) => ip,
                IpAddr::V6(_) => Ipv4Addr::ZERO,
            };
            let _ = write_sockaddr_in(addr_ptr, addrlen_ptr, src_ip, dgram.src_port);
            crate::task::scheduler::record_net_rx(copy_len as u64);
            copy_len as u64
        }
        LinuxSocketState::UdpV6 { local_port, .. } if local_port != 0 => {
            if buf_ptr == 0 || len > u32::MAX as u64 {
                return linux_err(EFAULT);
            }
            // MSG_DONTWAIT is per receive and must not change O_NONBLOCK.
            let nonblock = flags & MSG_DONTWAIT != 0 || fd_nonblock(fd);
            let dgram = match blocking::udp_receive(socket_id, &entry, local_port, flags, nonblock) {
                Ok(dgram) => dgram,
                Err(errno) => return linux_err(errno),
            };
            let copy_len = dgram.data.len().min(len as usize);
            if copy_len != 0
                && !handlers::helpers::copy_to_user_bytes(
                    buf_ptr,
                    &dgram.data[..copy_len],
                    copy_len,
                )
            {
                return linux_err(EFAULT);
            }
            let src_ip = match dgram.src_ip {
                IpAddr::V6(ip) => ip,
                IpAddr::V4(ip) => ipv4_mapped_v6(ip),
            };
            let _ = write_sockaddr_in6(addr_ptr, addrlen_ptr, src_ip, dgram.src_port);
            crate::task::scheduler::record_net_rx(copy_len as u64);
            copy_len as u64
        }
        LinuxSocketState::Udp { .. } | LinuxSocketState::UdpV6 { .. } | LinuxSocketState::New => {
            linux_err(EAGAIN)
        }
        LinuxSocketState::TcpConnectFailed { errno: 0 } => 0,
        _ => linux_err(ENOTCONN),
    }
}

pub(super) fn linux_sendmsg(fd: u32, msg_ptr: u64, flags: u64) -> u64 {
    let id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let Some(entry) = socket_entry(id) else { return linux_err(EBADF); };
    let msg = match Message::read(msg_ptr, false) {
        Ok(v) => v,
        Err(errno) => return linux_err(errno),
    };
    if msg.name != 0 && crate::task::confinement::current().is_some_and(|own| !own.has_internet()) {
        return linux_err(EPERM);
    }
    if let LinuxSocketState::UnixPair { tx, packet, .. } = entry.state {
        if packet || msg.capacity != 0 {
            return rights::send(fd, tx, &msg, flags, packet, None).unwrap_or_else(linux_err);
        }
    }
    if let LinuxSocketState::UnixDatagram(own) = entry.state {
        return own.send_message(fd, id, &entry, &msg, flags).unwrap_or_else(linux_err);
    }
    if matches!(entry.state, LinuxSocketState::Echo { .. } | LinuxSocketState::Route(_)) {
        if msg.count != 1 { return linux_err(EOPNOTSUPP); }
        return match msg.vector(0) {
            Ok((base, len)) => linux_sendto(fd, base, len, flags, msg.name, msg.namelen),
            Err(errno) => linux_err(errno),
        };
    }
    socket_send_iov(fd, &msg, flags, entry.kind)
}

pub(super) fn linux_sendmmsg(fd: u32, msgvec_ptr: u64, vlen: u64, flags: u64) -> u64 {
    // glibc batches the A and AAAA queries with sendmmsg. The header has
    // seven machine words, then a u32 result padded to word alignment.
    let compat = compat32();
    let word = if compat { 4 } else { 8 };
    let stride = word * 8;
    let mut sent = 0u64;
    for idx in 0..vlen.min(1024) {
        let Some(msg) = msgvec_ptr.checked_add(idx * stride) else {
            return if sent == 0 { linux_err(EFAULT) } else { sent };
        };
        let Some(len_ptr) = msg.checked_add(7 * word) else {
            return if sent == 0 { linux_err(EFAULT) } else { sent };
        };
        if (compat && len_ptr > (1u64 << 32) - 4)
            || !handlers::helpers::is_user_range_writable(len_ptr, 4)
        {
            return if sent == 0 { linux_err(EFAULT) } else { sent };
        }
        let ret = linux_sendmsg(fd, msg, flags);
        if (ret as i64) < 0 {
            return if sent == 0 { ret } else { sent };
        }
        if !handlers::helpers::copy_to_user_bytes(len_ptr, &(ret as u32).to_le_bytes(), 4) {
            return if sent == 0 { linux_err(EFAULT) } else { sent };
        }
        sent += 1;
    }
    sent
}

pub(super) fn linux_recvmsg(fd: u32, msg_ptr: u64, flags: u64) -> u64 {
    let id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let Some(entry) = socket_entry(id) else { return linux_err(EBADF); };
    let msg = match Message::read(msg_ptr, true) {
        Ok(v) => v,
        Err(errno) => return linux_err(errno),
    };
    if flags & ipv4_errors::MSG_ERRQUEUE != 0 && entry.kind == LinuxSocketKind::InetDatagram {
        return ipv4_errors::receive(id, msg.name, msg.namelen_ptr(), Some(&msg)).unwrap_or_else(linux_err);
    }
    if msg.count == 0 {
        return 0;
    }
    if let LinuxSocketState::UnixDatagram(own) = entry.state {
        let nonblock = fd_nonblock(fd) || flags & MSG_DONTWAIT != 0;
        if flags & blocking::MSG_PEEK != 0 {
            return own.peek_message(id, &entry, &msg, flags, nonblock).unwrap_or_else(linux_err);
        }
        return blocking::limit_pair(id, &entry, Side::Receive, nonblock, own.rx)
            .and_then(|()| rights::receive(fd, own.rx, &msg, flags, entry.passcred, true))
            .unwrap_or_else(linux_err);
    }
    if let LinuxSocketState::UnixPair { rx, packet, .. } = entry.state {
        return blocking::limit_pair(id, &entry, Side::Receive, fd_nonblock(fd) || flags & 0x40 != 0, rx)
            .and_then(|()| rights::receive(fd, rx, &msg, flags, entry.passcred, packet))
            .unwrap_or_else(linux_err);
    }
    if matches!(entry.state, LinuxSocketState::Route(_)) && entry.protocol == 0 {
        return route::recv(fd, id, 0, 0, flags, msg.name, msg.namelen_ptr(), Some(&msg));
    }
    let tcp = matches!(entry.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream);
    let mut total = 0;
    for index in 0..msg.count {
        let (base, len) = match msg.vector(index) {
            Ok(pair) => pair,
            Err(errno) => return if total == 0 { linux_err(errno) } else { total },
        };
        if len == 0 && tcp {
            continue;
        }
        if matches!(entry.state, LinuxSocketState::Route(_)) && entry.protocol == uevent::PROTOCOL {
            return uevent::recv(id, base, len, flags, msg.name, msg.namelen_ptr(), Some(&msg));
        }
        // A short stream read may complete immediately. Don't wait for
        // another TCP segment to fill a subsequent iovec.
        let read_flags = if total == 0 || flags & 0x100 != 0 { flags } else { flags | 0x40 };
        let ret = linux_recvfrom(fd, base, len, read_flags, msg.name, msg.namelen_ptr());
        if (ret as i64) < 0 {
            if total == 0 { return ret; }
            break;
        }
        total += ret;
        if !tcp || ret < len {
            break;
        }
    }
    match msg.finish(0, 0) {
        Ok(()) => total,
        Err(errno) => linux_err(errno),
    }
}

pub(super) fn linux_shutdown(fd: u32, how: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    match refresh_tcp_connect(socket_id) {
        Ok(_) => {}
        Err(errno) => return linux_err(errno),
    }
    if how > 2 { return linux_err(EINVAL); }
    let Some(entry) = socket_entry(socket_id) else { return linux_err(EBADF) };
    match entry.state {
        LinuxSocketState::UnixPair { rx, tx, .. } => {
            if how != 1 { anon_pipe::shutdown_channel(rx); }
            if how != 0 { anon_pipe::shutdown_channel(tx); }
            0
        }
        LinuxSocketState::UnixDatagram(own) => unix_dgram::shutdown(socket_id, own, how),
        LinuxSocketState::TcpConnected { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. } if how != 0 => {
            if stream::shutdown(tcp_id, entry.stream_key) { 0 } else { linux_err(ENOTCONN) }
        }
        _ => 0,
    }
}

pub(super) fn linux_getsockname(fd: u32, addr_ptr: u64, addrlen_ptr: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    if matches!(entry.kind, LinuxSocketKind::UnixStream | LinuxSocketKind::UnixSeqpacket | LinuxSocketKind::UnixDatagram) {
        return unix::socket_name(entry.state, false, addr_ptr, addrlen_ptr);
    }
    // The TCP control block holds the actual local address and port for
    // both active opens and accepted sockets, including loopback endpoints.
    let local = match entry.state {
        LinuxSocketState::TcpConnected { tcp_id, remote_ip, remote_port }
        | LinuxSocketState::TcpConnecting { tcp_id, remote_ip, remote_port } =>
            crate::net::tcp::local_endpoint(tcp_id, IpAddr::V4(Ipv4Addr(remote_ip)), remote_port),
        LinuxSocketState::TcpConnectedV6 { tcp_id, remote_ip, remote_port }
        | LinuxSocketState::TcpConnectingV6 { tcp_id, remote_ip, remote_port } =>
            crate::net::tcp::local_endpoint(tcp_id, IpAddr::V6(Ipv6Addr(remote_ip)), remote_port),
        LinuxSocketState::TcpBound { local_port, address }
        | LinuxSocketState::TcpListener { local_port, address, .. } => Some((address, local_port)),
        LinuxSocketState::New if entry.kind == LinuxSocketKind::InetStream =>
            Some((IpAddr::V4(Ipv4Addr::ZERO), 0)),
        LinuxSocketState::New if entry.kind == LinuxSocketKind::Inet6Stream =>
            Some((IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)),
        _ => None,
    };
    if let Some((address, port)) = local {
        return match address {
            IpAddr::V4(ip) if entry.kind == LinuxSocketKind::Inet6Stream => {
                write_sockaddr_in6(addr_ptr, addrlen_ptr, ipv4_mapped_v6(ip), port)
            }
            IpAddr::V4(ip) => write_sockaddr_in(addr_ptr, addrlen_ptr, ip, port),
            IpAddr::V6(ip) => write_sockaddr_in6(addr_ptr, addrlen_ptr, ip, port),
        };
    }
    let port = match entry.state {
        LinuxSocketState::Echo { id, .. } => id,
        LinuxSocketState::Route(r) => return route::write_addr(addr_ptr, addrlen_ptr, r.port, r.groups),
        LinuxSocketState::Udp { local_port, .. } | LinuxSocketState::UdpV6 { local_port, .. } => local_port,
        _ if matches!(entry.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream) =>
            return linux_err(ENOTCONN),
        _ => 0,
    };
    if entry.kind == LinuxSocketKind::Inet6Stream || entry.kind == LinuxSocketKind::Inet6Datagram {
        write_sockaddr_in6(addr_ptr, addrlen_ptr, datagram::source_v6(entry.state), port)
    } else {
        write_sockaddr_in(addr_ptr, addrlen_ptr, datagram::source(entry.state), port)
    }
}

pub(super) fn linux_getpeername(fd: u32, addr_ptr: u64, addrlen_ptr: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    match refresh_tcp_connect(socket_id) {
        Ok(true) => {}
        Ok(false) | Err(_) => return linux_err(ENOTCONN),
    }
    let entry = socket_entry(socket_id);
    match entry.map(|entry| entry.state) {
        Some(state @ (LinuxSocketState::UnixPair { .. } | LinuxSocketState::UnixDatagram(_))) => {
            unix::socket_name(state, true, addr_ptr, addrlen_ptr)
        }
        Some(LinuxSocketState::TcpConnected { remote_ip, remote_port, .. })
            if entry.is_some_and(|entry| entry.kind == LinuxSocketKind::Inet6Stream) =>
        {
            write_sockaddr_in6(addr_ptr, addrlen_ptr, ipv4_mapped_v6(Ipv4Addr(remote_ip)), remote_port)
        }
        Some(LinuxSocketState::TcpConnected {
            remote_ip,
            remote_port,
            ..
        })
        | Some(LinuxSocketState::Udp {
            remote_ip,
            remote_port,
            connected: true,
            ..
        }) => write_sockaddr_in(addr_ptr, addrlen_ptr, Ipv4Addr(remote_ip), remote_port),
        Some(LinuxSocketState::TcpConnectedV6 {
            remote_ip,
            remote_port,
            ..
        })
        | Some(LinuxSocketState::UdpV6 {
            remote_ip,
            remote_port,
            connected: true,
            ..
        }) => write_sockaddr_in6(addr_ptr, addrlen_ptr, Ipv6Addr(remote_ip), remote_port),
        Some(_) => linux_err(ENOTCONN),
        None => linux_err(EBADF),
    }
}

/// A duplex UNIX stream is two bounded, independently closable pipe
/// directions. Each socket owns exactly one reader and one writer until the
/// last dup/fork reference disappears, including close-on-exec.
pub(super) fn linux_socketpair(domain: u64, ty: u64, protocol: u64, sv: u64) -> u64 {
    use crate::task::scheduler;
    if domain != AF_UNIX {
        return linux_err(EAFNOSUPPORT);
    }
    if protocol != 0 {
        return linux_err(EPROTONOSUPPORT);
    }
    let datagram = matches!(ty & SOCK_TYPE_MASK, SOCK_DGRAM | SOCK_RAW);
    if !datagram && !matches!(ty & SOCK_TYPE_MASK, SOCK_STREAM | SOCK_SEQPACKET) {
        return linux_err(ESOCKTNOSUPPORT);
    }
    if ty & !(SOCK_TYPE_MASK | SOCK_CLOEXEC | SOCK_NONBLOCK) != 0 {
        return linux_err(EINVAL);
    }
    if !handlers::helpers::is_user_range_accessible(sv, 8) {
        return linux_err(EFAULT);
    }
    let Some(peer) = unix::Peer::current() else { return linux_err(ESRCH) };
    let packet = ty & SOCK_TYPE_MASK == SOCK_SEQPACKET;
    let kind = if datagram { LinuxSocketKind::UnixDatagram }
        else if packet { LinuxSocketKind::UnixSeqpacket } else { LinuxSocketKind::UnixStream };
    let Some(a) = socket_alloc(kind, 0) else {
        return linux_err(ENOMEM);
    };
    let Some(b) = socket_alloc(kind, 0) else {
        socket_decref(a);
        return linux_err(ENOMEM);
    };
    let states = if datagram {
        unix_dgram::Datagram::pair().map(|pair| pair.map(LinuxSocketState::UnixDatagram))
    } else {
        channel_pair(packet, peer)
    };
    let Some(states) = states else {
        socket_decref(a);
        socket_decref(b);
        return linux_err(ENOMEM);
    };
    for (id, state) in [a, b].into_iter().zip(states) {
        socket_set_state(id, state);
    }
    let mut fds = [0; 2];
    for (i, id) in [a, b].into_iter().enumerate() {
        let Some(fd) = scheduler::current_fd_alloc(FdKind::LinuxSocket { socket_id: id }) else {
            if i == 0 {
                socket_decref(a);
            } else {
                linux_close(fds[0] as u64);
            }
            socket_decref(b);
            return linux_err(24); // EMFILE
        };
        scheduler::current_fd_set_cloexec(fd, ty & SOCK_CLOEXEC != 0);
        scheduler::current_fd_set_nonblock(fd, ty & SOCK_NONBLOCK != 0);
        fds[i] = fd;
    }
    let mut out = [0; 8];
    out[..4].copy_from_slice(&fds[0].to_le_bytes());
    out[4..].copy_from_slice(&fds[1].to_le_bytes());
    if !handlers::helpers::copy_to_user_bytes(sv, &out, 8) {
        for fd in fds {
            linux_close(fd as u64);
        }
        return linux_err(EFAULT);
    }
    0
}

fn channel_pair(packet: bool, peer: unix::Peer) -> Option<[LinuxSocketState; 2]> {
    let rx = anon_pipe::create_socket(packet);
    let tx = anon_pipe::create_socket(packet);
    if rx == 0 || tx == 0 {
        for pipe in [rx, tx] {
            if pipe != 0 {
                anon_pipe::decref_read(pipe);
                anon_pipe::decref_write(pipe);
            }
        }
        return None;
    }
    Some([(rx, tx), (tx, rx)].map(|(rx, tx)| LinuxSocketState::UnixPair { rx, tx, packet, peer }))
}

pub(super) fn pair_read(rx: u32, ptr: u64, len: u64, nonblock: bool) -> u64 {
    pair_read_info(rx, ptr, len, nonblock, &mut None)
}

fn pair_read_info(rx: u32, ptr: u64, len: u64, nonblock: bool, info: &mut Option<anon_pipe::PacketInfo>) -> u64 {
    if len == 0 { return 0; }
    let limit = if len > anon_pipe::PIPE_BUF_SIZE as u64 { anon_pipe::read_limit(rx) } else { anon_pipe::PIPE_BUF_SIZE };
    let n = len.min(limit as u64) as usize;
    pair_read_bounded(rx, ptr, n, nonblock, info)
}

fn pair_read_bounded(rx: u32, ptr: u64, n: usize, nonblock: bool, info: &mut Option<anon_pipe::PacketInfo>) -> u64 {
    if !handlers::helpers::is_user_range_accessible(ptr, n as u64) {
        return linux_err(EFAULT);
    }
    let mut bytes = alloc::vec![0; n];
    let actual = anon_pipe::read_with_info(rx, &mut bytes, nonblock, true, info);
    if actual == anon_pipe::INTERRUPTED { return linux_err(EINTR); }
    if actual == u32::MAX {
        return linux_err(EAGAIN);
    }
    if actual != 0 && !handlers::helpers::copy_to_user_bytes(ptr, &bytes[..actual as usize], n) {
        return linux_err(EFAULT);
    }
    actual as u64
}

pub(super) fn pair_write(tx: u32, packet: bool, ptr: u64, len: u64, nonblock: bool) -> u64 {
    pair_send(tx, packet, ptr, len, nonblock, 0)
}

/// Bytes to send: from the memory of the program or read by the kernel.
#[derive(Clone, Copy)]
pub(super) enum Payload<'a> {
    User(u64),
    Kernel(&'a [u8]),
}

impl<'a> Payload<'a> {
    fn part(&self, at: u64, len: usize) -> Option<alloc::borrow::Cow<'a, [u8]>> {
        use alloc::borrow::Cow;
        match *self {
            Self::User(ptr) => handlers::helpers::copy_user_bytes(ptr.wrapping_add(at), len, len).map(Cow::Owned),
            Self::Kernel(data) => data.get(at as usize..at as usize + len).map(Cow::Borrowed),
        }
    }
}

fn pair_send(tx: u32, packet: bool, ptr: u64, len: u64, nonblock: bool, flags: u64) -> u64 {
    pair_send_data(tx, packet, Payload::User(ptr), len, nonblock, flags)
}

pub(super) fn pair_send_data(tx: u32, packet: bool, data: Payload, len: u64, nonblock: bool, flags: u64) -> u64 {
    let nonblock = nonblock || flags & 0x40 != 0;
    let nosignal = packet || flags & MSG_NOSIGNAL != 0;
    let info = if packet {
        anon_pipe::PacketInfo {
            rights: None,
            pid: crate::task::scheduler::linux_process_id(),
            uid: handlers::sys_getuid() as u16,
            gid: handlers::sys_getgid() as u16,
            len: 0,
            from: None,
        }
    } else { anon_pipe::PacketInfo::default() };
    if packet && len > anon_pipe::UNIX_PACKET_MAX as u64 { return linux_err(90); } // EMSGSIZE
    if len == 0 {
        if !packet { return 0; }
        return match anon_pipe::write_with_info(tx, &[], nonblock, true, info, nosignal) {
            anon_pipe::FULL => linux_err(EAGAIN),
            anon_pipe::INTERRUPTED => linux_err(EINTR),
            u32::MAX => linux_err(32),
            _ => 0,
        };
    }
    // A packet must fit whole. Only streams may return a short write.
    let limit = if packet {
        anon_pipe::UNIX_PACKET_MAX as u64
    } else if len > anon_pipe::PIPE_BUF_SIZE as u64 {
        anon_pipe::capacity(tx).unwrap_or(anon_pipe::PIPE_BUF_SIZE as u32).min(256 * 1024) as u64
    } else {
        anon_pipe::PIPE_BUF_SIZE as u64
    };
    let n = len.min(limit) as usize;
    let Some(bytes) = data.part(0, n) else {
        return linux_err(EFAULT);
    };
    match anon_pipe::write_with_info(tx, &bytes, nonblock, true, info, nosignal) {
        anon_pipe::INTERRUPTED => linux_err(EINTR),
        u32::MAX => linux_err(32), // EPIPE
        0 => linux_err(EAGAIN),
        n => n as u64,
    }
}

fn set_tcp_option(id: u32, level: u64, opt: u64, ptr: u64, len: u64) -> Result<u64, i32> {
    if !matches!(
        (level, opt),
        (IPPROTO_TCP, TCP_NODELAY | TCP_KEEPIDLE | TCP_KEEPINTVL | TCP_KEEPCNT | TCP_USER_TIMEOUT)
            | (SOL_SOCKET, SO_KEEPALIVE | SO_REUSEADDR | SO_SNDBUF)
    ) {
        return Err(ENOPROTOOPT);
    }
    if (len as i32) < 4 { return Err(EINVAL); }
    let bytes = handlers::helpers::copy_user_bytes(ptr, 4, 4).ok_or(EFAULT)?;
    let value = i32::from_ne_bytes(bytes.try_into().unwrap());
    apply_tcp_option(id, level, opt, value, None)
}

// WSAIoctl supplies both timers in milliseconds. Round up to the native
// transport's one-second resolution, never sending earlier than requested.
// Publish the timers and enable bit together even on a connected stream.
fn set_tcp_keepalive(id: u32, enabled: u64, idle: u64, interval: u64) -> Result<u64, i32> {
    let timers = if enabled != 0 {
        let seconds = |ms: u64| {
            u16::try_from(ms.div_ceil(1000)).ok().filter(|n| *n != 0).ok_or(EINVAL)
        };
        Some((seconds(idle)?, seconds(interval)?))
    } else {
        None
    };
    apply_tcp_option(id, SOL_SOCKET, SO_KEEPALIVE, i32::from(enabled != 0), timers)
}

fn apply_tcp_option(id: u32, level: u64, opt: u64, value: i32, timers: Option<(u16, u16)>) -> Result<u64, i32> {
    let mut table = LINUX_SOCKETS.lock();
    let socket = &mut table[socket_index(id).ok_or(EBADF)?];
    if !socket.in_use { return Err(EBADF); }
    if !matches!(socket.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream) {
        return Err(ENOPROTOOPT);
    }
    let mut options = socket.tcp_options;
    match (level, opt) {
        (IPPROTO_TCP, TCP_NODELAY) => options.no_delay = value != 0,
        (SOL_SOCKET, SO_REUSEADDR) if socket.exclusive_address && value != 0 => return Err(EINVAL),
        (SOL_SOCKET, SO_REUSEADDR) => options.reuse_address = value != 0,
        (SOL_SOCKET, SO_SNDBUF) if value >= 0 => {
            // Retain at least one segment for retransmission. A reduction
            // only limits fresh writes, never discards unacknowledged data.
            use crate::net::tcp::tcb;
            options.send_capacity = (value as usize).clamp(tcb::MSS, tcb::MAX_SEND_BUF) as u32;
        }
        (IPPROTO_TCP, TCP_KEEPIDLE) if (1..=32767).contains(&value) =>
            options.keep_idle_secs = value as u16,
        (IPPROTO_TCP, TCP_KEEPINTVL) if (1..=32767).contains(&value) =>
            options.keep_interval_secs = value as u16,
        (IPPROTO_TCP, TCP_KEEPCNT) if (1..=127).contains(&value) =>
            options.keep_count = value as u8,
        (IPPROTO_TCP, TCP_USER_TIMEOUT) if value >= 0 => options.user_timeout_ms = value as u32,
        (SOL_SOCKET, SO_KEEPALIVE) => {
            options.keepalive = value != 0;
            if let Some((idle, interval)) = timers {
                options.keep_idle_secs = idle;
                options.keep_interval_secs = interval;
            }
        }
        _ => return Err(EINVAL),
    }
    let key = socket.stream_key;
    let active = match socket.state {
        LinuxSocketState::TcpConnected { tcp_id, .. } | LinuxSocketState::TcpConnecting { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. } | LinuxSocketState::TcpConnectingV6 { tcp_id, .. } => {
            if !stream::configure(tcp_id, key, options) { return Err(ENOTCONN); }
            Some(tcp_id)
        }
        _ => None,
    };
    socket.tcp_options = options;
    drop(table);
    if opt == TCP_NODELAY && options.no_delay {
        if let Some(tcp_id) = active { stream::pump(tcp_id, key); }
    }
    Ok(0)
}

pub(super) fn linux_setsockopt(
    fd: u32,
    level: u64,
    optname: u64,
    optval: u64,
    optlen: u64,
) -> u64 {
    let id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(e) => return linux_err(e),
    };
    let tcp = || socket_entry(id).is_some_and(|s| {
        matches!(s.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream)
    });
    if level == IPPROTO_TCP
        || (level == SOL_SOCKET && (optname == SO_KEEPALIVE || optname == SO_REUSEADDR && tcp()))
    {
        return set_tcp_option(id, level, optname, optval, optlen).unwrap_or_else(linux_err);
    }
    if socket_entry(id).is_some_and(|s| datagram_options::handles(s.kind, level, optname)) {
        return datagram_options::configure(id, optname, optval, optlen).unwrap_or_else(linux_err);
    }
    if level == 0 && optname == ipv4_errors::IP_RECVERR {
        return ipv4_errors::configure(id, optval, optlen).unwrap_or_else(linux_err);
    }
    if level == dual_stack::IPPROTO_IPV6 && optname == dual_stack::IPV6_V6ONLY {
        return dual_stack::configure(id, optval, optlen).unwrap_or_else(linux_err);
    }
    if level == SOL_SOCKET && optname == SO_PASSCRED {
        if optlen < 4 { return linux_err(EINVAL); }
        let Some(data) = handlers::helpers::copy_user_bytes(optval, 4, 4) else { return linux_err(EFAULT) };
        let Some(i) = socket_index(id) else { return linux_err(EBADF) };
        let mut table = LINUX_SOCKETS.lock();
        let enabled = data != [0; 4];
        match table[i].state {
            LinuxSocketState::UnixPair { rx, packet: false, .. } => {
                if !anon_pipe::set_stream_passcred(rx, enabled) {
                    return linux_err(EBADF);
                }
            }
            LinuxSocketState::UnixPair { packet: true, .. } | LinuxSocketState::UnixDatagram(_) => {}
            LinuxSocketState::Route(_) if table[i].protocol == uevent::PROTOCOL => {}
            _ => return linux_err(EOPNOTSUPP),
        }
        table[i].passcred = enabled;
        return 0;
    }
    if level == SOL_SOCKET {
        if let Some(result) = blocking::set_timeout(id, optname, optval, optlen) {
            return result;
        }
    }
    0
}

pub(super) fn linux_getsockopt(fd: u32, level: u64, optname: u64, optval: u64, optlen: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    if optlen == 0 || !handlers::helpers::is_user_range_writable(optlen, 4) {
        return linux_err(EFAULT);
    }
    let len = unsafe { core::ptr::read_unaligned(optlen as *const i32) };
    if len < 0 {
        return linux_err(EINVAL);
    }
    if level == SOL_SOCKET && optname == SO_PEERCRED {
        let Some(entry) = socket_entry(socket_id) else { return linux_err(EBADF) };
        let LinuxSocketState::UnixPair { peer, .. } = entry.state else {
            return linux_err(ENOTCONN);
        };
        return peer.copy_out(optval, optlen, len as usize);
    }
    if level == SOL_SOCKET {
        let Some(entry) = socket_entry(socket_id) else { return linux_err(EBADF) };
        if let Some(result) = blocking::get_timeout(&entry, optname, optval, optlen, len as usize) {
            return result;
        }
    }
    let len = len.min(4) as u32;
    if len > 0 && !handlers::helpers::is_user_range_writable(optval, len as u64) {
        return linux_err(EFAULT);
    }
    let Some(socket) = socket_entry(socket_id) else {
        return linux_err(EBADF);
    };
    let value = if datagram_options::handles(socket.kind, level, optname) {
        datagram_options::get(&socket, optname).unwrap_or(0)
    } else if level == IPPROTO_TCP || (level == SOL_SOCKET && matches!(optname, SO_KEEPALIVE | SO_REUSEADDR)) {
        if !matches!(socket.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream) {
            return linux_err(ENOPROTOOPT);
        }
        match (level, optname) {
            (IPPROTO_TCP, TCP_NODELAY) => socket.tcp_options.no_delay as u32,
            (IPPROTO_TCP, TCP_KEEPIDLE) => socket.tcp_options.keep_idle_secs as u32,
            (IPPROTO_TCP, TCP_KEEPINTVL) => socket.tcp_options.keep_interval_secs as u32,
            (IPPROTO_TCP, TCP_KEEPCNT) => socket.tcp_options.keep_count as u32,
            (IPPROTO_TCP, TCP_USER_TIMEOUT) => socket.tcp_options.user_timeout_ms,
            (SOL_SOCKET, SO_KEEPALIVE) => socket.tcp_options.keepalive as u32,
            (SOL_SOCKET, SO_REUSEADDR) => socket.tcp_options.reuse_address as u32,
            _ => return linux_err(ENOPROTOOPT),
        }
    } else if level == dual_stack::IPPROTO_IPV6 && optname == dual_stack::IPV6_V6ONLY {
        if !dual_stack::is_v6(socket.kind) {
            return linux_err(ENOPROTOOPT);
        }
        socket.v6only as u32
    } else if level == 0 && optname == ipv4_errors::IP_RECVERR {
        if socket.kind != LinuxSocketKind::InetDatagram {
            return linux_err(92); // ENOPROTOOPT
        }
        socket.errors.enabled as u32
    } else if level == SOL_SOCKET && optname == SO_TYPE {
        // Python refuses TLS on anything that is not a stream.
        (match socket.kind {
            LinuxSocketKind::UnixStream | LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream => SOCK_STREAM,
            LinuxSocketKind::InetDatagram | LinuxSocketKind::Inet6Datagram | LinuxSocketKind::UnixDatagram => SOCK_DGRAM,
            LinuxSocketKind::UnixSeqpacket => SOCK_SEQPACKET,
            LinuxSocketKind::Route => match socket.state {
                LinuxSocketState::Route(route::Route { raw: true, .. }) => SOCK_RAW,
                _ => SOCK_DGRAM,
            },
            LinuxSocketKind::Empty => return linux_err(EBADF),
        }) as u32
    } else if level == SOL_SOCKET && optname == SO_PASSCRED {
        socket.passcred as u32
    } else if level == SOL_SOCKET && matches!(optname, SO_SNDBUF | SO_RCVBUF) {
        // IPC libraries use SO_SNDBUF to split writes. Report queue capacity,
        // which stays fixed while the amount of free space fluctuates.
        let send = optname == SO_SNDBUF;
        match socket.state {
            LinuxSocketState::UnixDatagram(own) => anon_pipe::capacity(own.rx).unwrap_or(0),
            LinuxSocketState::UnixPair { rx, tx, .. } => {
                let Some(bytes) = anon_pipe::capacity(if send { tx } else { rx }) else {
                    return linux_err(EBADF);
                };
                bytes
            }
            _ if matches!(
                socket.kind,
                LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream
            ) =>
            {
                use crate::net::tcp::tcb;
                if send {
                    socket.tcp_options.send_capacity
                } else {
                    tcb::RECV_BUF_SIZE as u32
                }
            }
            _ => return linux_err(92), // ENOPROTOOPT
        }
    } else if level == SOL_SOCKET && optname == SO_ERROR {
        let mut so_error = match socket.state {
            LinuxSocketState::TcpConnected { tcp_id, .. } | LinuxSocketState::TcpConnectedV6 { tcp_id, .. }
                if stream::timed_out(tcp_id, socket.stream_key, true) => ETIMEDOUT,
            _ => 0,
        };
        match refresh_tcp_connect(socket_id) {
            Ok(_) => {}
            Err(errno) => {
                so_error = errno;
                let _ = socket_set_state(socket_id, blocking::TOLD);
            }
        }
        if let Some(LinuxSocketEntry {
            state: LinuxSocketState::TcpConnectFailed { errno },
            ..
        }) = socket_entry(socket_id)
        {
            so_error = errno;
            let _ = socket_set_state(socket_id, blocking::TOLD);
        }
        so_error as u32
    } else {
        0
    };
    if (len > 0
        && !handlers::helpers::copy_to_user_bytes(optval, &value.to_ne_bytes()[..len as usize], 4))
        || !handlers::helpers::copy_to_user_bytes(optlen, &len.to_ne_bytes(), 4)
    {
        return linux_err(EFAULT);
    }
    0
}

pub(super) fn socket_read(fd: u32, buf_ptr: u64, len: u64) -> u64 {
    socket_read_flags(fd, buf_ptr, len, 0)
}

fn socket_read_flags(fd: u32, buf_ptr: u64, len: u64, flags: u64) -> u64 {
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    if let Err(errno) = blocking::connected(socket_id, Side::Receive, fd_nonblock(fd) || flags & 0x40 != 0) {
        return linux_err(errno);
    }
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    match entry.state {
        LinuxSocketState::Echo { .. } => linux_recvfrom(fd, buf_ptr, len, flags, 0, 0),
        LinuxSocketState::UnixPair { .. } | LinuxSocketState::UnixDatagram(_) => linux_recvfrom(fd, buf_ptr, len, flags, 0, 0),
        LinuxSocketState::TcpConnected { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. } => {
            if len == 0 {
                return 0;
            }
            if buf_ptr == 0 || len > u32::MAX as u64 {
                return linux_err(EFAULT);
            }
            let recv_len = (len as usize).min(TCP_RECV_COPY_CHUNK);
            if !handlers::helpers::is_user_range_writable(buf_ptr, recv_len as u64) {
                return linux_err(EFAULT);
            }
            let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
            let mut buf = [0u8; TCP_RECV_COPY_CHUNK];
            match blocking::tcp_receive(socket_id, &entry, tcp_id, &mut buf, buf_ptr, len, flags, nonblock) {
                Ok(n) => {
                    crate::task::scheduler::record_net_rx(n);
                    super::trace::trace_socket_io("net-rx", fd, socket_id, len, n, buf_ptr);
                    n
                }
                Err(errno) => linux_err(errno),
            }
        }
        LinuxSocketState::Route(_) | LinuxSocketState::Udp { .. } | LinuxSocketState::UdpV6 { .. } => {
            linux_recvfrom(fd, buf_ptr, len, flags, 0, 0)
        }
        LinuxSocketState::TcpConnectFailed { errno: 0 } => 0,
        _ => linux_err(ENOTCONN),
    }
}

pub(super) fn socket_write(fd: u32, buf_ptr: u64, len: u64) -> u64 {
    socket_write_flags(fd, buf_ptr, len, 0)
}

fn socket_write_flags(fd: u32, buf_ptr: u64, len: u64, flags: u64) -> u64 {
    socket_write_data(fd, Payload::User(buf_ptr), len, flags)
}

pub(super) fn socket_write_data(fd: u32, payload: Payload, len: u64, flags: u64) -> u64 {
    let buf_ptr = if let Payload::User(ptr) = payload { Some(ptr) } else { None };
    let socket_id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    if let Err(errno) = blocking::connected(socket_id, Side::Send, fd_nonblock(fd) || flags & 0x40 != 0) {
        return linux_err(errno);
    }
    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return linux_err(EBADF),
    };
    match entry.state {
        LinuxSocketState::Echo { .. } | LinuxSocketState::Route(_) => {
            buf_ptr.map_or_else(|| linux_err(EINVAL), |ptr| linux_sendto(fd, ptr, len, flags, 0, 0))
        }
        LinuxSocketState::UnixDatagram(own) => {
            let nonblock = fd_nonblock(fd) || flags & MSG_DONTWAIT != 0;
            own.send(socket_id, &entry, payload, len, (0, 0), nonblock).unwrap_or_else(linux_err)
        }
        LinuxSocketState::UnixPair { tx, packet, .. } => {
            let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
            match blocking::limit_pair(socket_id, &entry, Side::Send, nonblock, tx) {
                Ok(()) => pair_send_data(tx, packet, payload, len, nonblock, flags),
                Err(errno) => linux_err(errno),
            }
        }
        LinuxSocketState::TcpConnected { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. } => {
            let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
            let mut total = 0usize;
            while total < len as usize {
                let chunk_len = ((len as usize) - total).min(64 * 1024);
                let data = match payload.part(total as u64, chunk_len) {
                    Some(data) => data,
                    None => {
                        return if total > 0 {
                            total as u64
                        } else {
                            linux_err(EFAULT)
                        }
                    }
                };
                let sent = match stream::write(tcp_id, entry.stream_key, &data, 0) {
                    Ok(n) => n,
                    Err(stream::SendError::WouldBlock) if !nonblock => {
                        // A blocking call returns when all bytes are queued.
                        let result = blocking::wait(socket_id, &entry, Side::Send, false, || {
                            stream::writable(tcp_id, entry.stream_key) != Ok(false)
                        });
                        match result {
                            Ok(()) => continue,
                            Err(_) if total > 0 => break,
                            Err(errno) => return linux_err(errno),
                        }
                    }
                    Err(_) if total > 0 => break,
                    Err(stream::SendError::WouldBlock) => return linux_err(EAGAIN),
                    Err(stream::SendError::Closed) if stream::timed_out(tcp_id, entry.stream_key, true) => {
                        return linux_err(ETIMEDOUT);
                    }
                    Err(stream::SendError::Closed) => return linux_err(32), // EPIPE
                    Err(stream::SendError::NoMemory) => return linux_err(ENOMEM),
                };
                crate::task::scheduler::record_net_tx(sent as u64);
                total += sent;
                if nonblock && sent != chunk_len {
                    break;
                }
            }
            if let Some(ptr) = buf_ptr {
                super::trace::trace_socket_io("net-tx", fd, socket_id, len, total as u64, ptr);
            }
            total as u64
        }
        LinuxSocketState::Udp {
            connected: true, ..
        }
        | LinuxSocketState::UdpV6 {
            connected: true, ..
        } => buf_ptr.map_or_else(|| linux_err(EINVAL), |ptr| linux_sendto(fd, ptr, len, 0, 0, 0)),
        _ => linux_err(ENOTCONN),
    }
}

pub(crate) fn socket_incref(socket_id: u32) {
    try_socket_incref(socket_id);
}

pub(crate) fn try_socket_incref(socket_id: u32) -> bool {
    let Some(idx) = socket_index(socket_id) else { return false; };
    let mut table = LINUX_SOCKETS.lock();
    let entry = &mut table[idx];
    if !entry.in_use || entry.refs == u16::MAX {
        return false;
    }
    entry.refs += 1;
    true
}

pub(crate) fn socket_decref(socket_id: u32) {
    let Some(idx) = socket_index(socket_id) else {
        return;
    };
    let (close_state, network) = {
        let mut table = LINUX_SOCKETS.lock();
        if !table[idx].in_use {
            return;
        }
        if table[idx].refs > 1 {
            table[idx].refs -= 1;
            return;
        }
        let closing = (table[idx].state, table[idx].network);
        table[idx] = LinuxSocketEntry::EMPTY;
        table.free = table.free.min(idx);
        closing
    };
    // A close after setns, or a close by a reaper, must never release a
    // different endpoint with the same port or TCB slot in another stack.
    if network == netns::current_id() {
        close_socket_state(close_state);
    } else if let Ok(binding) = netns::lookup(network) {
        let previous = crate::task::scheduler::set_current_network_namespace(binding);
        close_socket_state(close_state);
        crate::task::scheduler::set_current_network_namespace(previous);
    }
    netns::unpin(network);
}

pub(super) fn socket_readiness(socket_id: u32, events: i16) -> (i16, u64, u32) {
    const POLLIN: i16 = 0x0001;
    const POLLOUT: i16 = 0x0004;
    const POLLERR: i16 = 0x0008;
    const POLLHUP: i16 = 0x0010;

    let entry = match socket_entry(socket_id) {
        Some(entry) => entry,
        None => return (POLLERR, 0, 0),
    };

    let ready = match entry.state {
        LinuxSocketState::Echo { id, .. } => {
            let available = crate::net::namespace::current().echo_available(id);
            events & if available > 0 { POLLIN | POLLOUT } else { POLLOUT }
        }
        LinuxSocketState::Route(r) => {
            let (readable, epoch) = r.readiness(entry.protocol);
            return (events & if readable { POLLIN | POLLOUT } else { POLLOUT }, epoch, 0);
        }
        LinuxSocketState::UnixBound { token } if unix::ready(token) => events & POLLIN,
        LinuxSocketState::UnixDatagram(own) => return own.readiness(events),
        LinuxSocketState::UnixPair { rx, tx, .. } => {
            let (available, eof, writes) = anon_pipe::read_status(rx);
            let (room, broken, reads) = anon_pipe::write_status(tx);
            let mut result = 0;
            if eof || available { result |= events & POLLIN; }
            if eof {
                result |= events & 0x2000; // POLLRDHUP
                if broken { result |= POLLHUP; }
            }
            if broken { result |= POLLERR; }
            if !broken && room {
                result |= events & POLLOUT;
            }
            return (result, writes as u64, reads);
        }
        LinuxSocketState::TcpConnecting { .. } | LinuxSocketState::TcpConnectingV6 { .. } => {
            match refresh_tcp_connect(socket_id) {
                Ok(true) => events & POLLOUT,
                Ok(false) => 0,
                Err(_) => (events & POLLOUT) | POLLERR,
            }
        }
        // The reason is known, what remains is a stream that ended both ways.
        LinuxSocketState::TcpConnectFailed { errno: 0 } => (events & (POLLIN | POLLOUT | 0x2000)) | POLLHUP,
        LinuxSocketState::TcpConnectFailed { .. } => (events & POLLOUT) | POLLERR,
        // As on Linux, a stream without a connection has already ended.
        LinuxSocketState::New if matches!(entry.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream) => {
            (events & POLLOUT) | POLLHUP
        }
        LinuxSocketState::TcpConnected { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. } => {
            let (input, output) = stream::sequence(tcp_id);
            let mut revents = 0;
            if events & POLLOUT != 0 {
                match stream::writable(tcp_id, entry.stream_key) {
                    Ok(true) => revents |= POLLOUT,
                    Ok(false) => {}
                    Err(_) => revents |= POLLERR,
                }
            }
            if events & POLLIN != 0 {
                match crate::net::tcp::recv_available(tcp_id) {
                    u32::MAX => revents |= POLLERR | POLLHUP,
                    n if n == u32::MAX - 1 => revents |= POLLIN | POLLHUP,
                    n if n > 0 && n != u32::MAX => revents |= POLLIN,
                    _ => {}
                }
            }
            return (revents, input, output);
        }
        LinuxSocketState::Udp { local_port, .. } | LinuxSocketState::UdpV6 { local_port, .. } => {
            let mut revents = if entry.errors.pending() { POLLERR } else { 0 };
            if events & POLLOUT != 0 {
                revents |= POLLOUT;
            }
            let (readable, arrivals) = crate::net::udp::readiness(local_port);
            if readable && local_port != 0 {
                revents |= events & POLLIN;
            }
            return (revents, arrivals, 0);
        }
        LinuxSocketState::TcpListener { listener_id, .. } => {
            let v6 = entry.kind == LinuxSocketKind::Inet6Stream;
            let state = |v6| crate::net::tcp::connect::listener_readiness(listener_id, v6);
            let both = state(v6).and_then(|(ready, epoch)| {
                if !v6 { return Some((ready, epoch)); }
                state(false).map(|(more, count)| (ready || more, epoch.wrapping_add(count)))
            });
            return match both {
                Some((pending, epoch)) => (if pending { events & POLLIN } else { 0 }, epoch as u64, 0),
                None => (POLLERR | POLLHUP, 0, 0),
            };
        }
        _ => 0,
    };
    (ready, 0, 0)
}

pub(super) fn linux_socket_fionread(socket_id: u32, arg: u64) -> u64 {
    if arg == 0 || !handlers::helpers::is_user_range_accessible(arg, 4) {
        return linux_err(EFAULT);
    }
    let mut available = 0u32;
    if let Some(LinuxSocketState::UnixPair { rx, .. }) = socket_entry(socket_id).map(|s| s.state) {
        unsafe { write_u32(arg, 0, anon_pipe::bytes_available(rx)) };
        return 0;
    }
    if let Some(LinuxSocketState::UnixDatagram(own)) = socket_entry(socket_id).map(|s| s.state) {
        // The size of the next message, not of all.
        let next = anon_pipe::peek_packet(own.rx, 0).map_or(0, |(_, len, _)| len);
        unsafe { write_u32(arg, 0, next as u32) };
        return 0;
    }
    match refresh_tcp_connect(socket_id) {
        Ok(_) => {}
        Err(errno) => return linux_err(errno),
    }
    if let Some(LinuxSocketEntry {
        state:
            LinuxSocketState::TcpConnected { tcp_id, .. }
            | LinuxSocketState::TcpConnectedV6 { tcp_id, .. },
        ..
    }) = socket_entry(socket_id)
    {
        available = match crate::net::tcp::recv_available(tcp_id) {
            n if n == u32::MAX || n == u32::MAX - 1 => 0,
            n => n,
        };
    } else if let Some(LinuxSocketEntry {
        state: LinuxSocketState::Udp { local_port, .. } | LinuxSocketState::UdpV6 { local_port, .. },
        ..
    }) = socket_entry(socket_id)
    {
        available = if local_port == 0 {
            0
        } else {
            crate::net::udp::recv_available(local_port)
        };
    }
    unsafe {
        write_u32(arg, 0, available);
    }
    0
}

fn socket_alloc(kind: LinuxSocketKind, protocol: u16) -> Option<u32> {
    socket_alloc_with_options(kind, protocol, stream::Options::default())
}

fn socket_alloc_with_options(kind: LinuxSocketKind, protocol: u16, tcp_options: stream::Options) -> Option<u32> {
    let owner_uid = crate::task::scheduler::current_thread_linux_ids(true).3;
    let network = netns::pin_current();
    loop {
        let mut table = LINUX_SOCKETS.lock();
        let free = table.free;
        if let Some(idx) = table[free..].iter().position(|entry| !entry.in_use).map(|i| free + i) {
            table.free = idx + 1;
            table[idx] = LinuxSocketEntry {
                in_use: true,
                refs: 1,
                owner_uid,
                mode: 0o777,
                network,
                passcred: false,
                exclusive_address: false,
                v6only: false,
                stream_key: NEXT_STREAM_KEY.fetch_add(1, Ordering::Relaxed),
                tcp_options,
                datagram_options: datagram_options::Options::DEFAULT,
                errors: ipv4_errors::Queue::EMPTY,
                timeouts: [0; 2],
                kind,
                protocol,
                state: match kind {
                    LinuxSocketKind::InetDatagram => LinuxSocketState::Udp {
                        local_port: 0,
                        remote_ip: [0; 4],
                        remote_port: 0,
                        connected: false,
                    },
                    LinuxSocketKind::Inet6Datagram => LinuxSocketState::UdpV6 {
                        local_port: 0,
                        remote_ip: [0; 16],
                        remote_port: 0,
                        connected: false,
                    },
                    LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream => {
                        LinuxSocketState::New
                    }
                    LinuxSocketKind::UnixStream | LinuxSocketKind::UnixSeqpacket | LinuxSocketKind::UnixDatagram => LinuxSocketState::New,
                    LinuxSocketKind::Route => LinuxSocketState::Route(route::Route::default()),
                    LinuxSocketKind::Empty => LinuxSocketState::Empty,
                },
            };
            return Some((idx + 1) as u32);
        }
        let len = table.len();
        table.free = len;
        drop(table);
        if !grow_socket_table(len) {
            break;
        }
    }
    netns::unpin(network);
    None
}

fn socket_alloc_connected_tcp(
    tcp_id: u32,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    options: stream::Options,
    kind: LinuxSocketKind,
) -> Option<u32> {
    let socket_id = socket_alloc_with_options(kind, IPPROTO_TCP as u16, options)?;
    if socket_set_state(
        socket_id,
        LinuxSocketState::TcpConnected {
            tcp_id,
            remote_ip: remote_ip.0,
            remote_port,
        },
    ) {
        Some(socket_id)
    } else {
        socket_decref(socket_id);
        None
    }
}

fn socket_alloc_connected_tcp_v6(
    tcp_id: u32,
    remote_ip: Ipv6Addr,
    remote_port: u16,
    options: stream::Options,
) -> Option<u32> {
    let socket_id = socket_alloc_with_options(LinuxSocketKind::Inet6Stream, IPPROTO_TCP as u16, options)?;
    if socket_set_state(
        socket_id,
        LinuxSocketState::TcpConnectedV6 {
            tcp_id,
            remote_ip: remote_ip.0,
            remote_port,
        },
    ) {
        Some(socket_id)
    } else {
        socket_decref(socket_id);
        None
    }
}

fn socket_index(socket_id: u32) -> Option<usize> {
    let idx = socket_id.checked_sub(1)? as usize;
    if idx < SOCKET_SLOTS.load(Ordering::Acquire) {
        Some(idx)
    } else {
        None
    }
}

/// The TCP connection of a connected socket.
pub(super) fn connection(socket_id: u32) -> Option<u32> {
    connection_of(&socket_entry(socket_id)?)
}

/// What wakes a thread that waits for a socket.
pub(super) enum Wakes {
    /// The channels of a connected Unix socket.
    Pair { rx: u32, tx: u32 },
    /// A listening Unix socket.
    Listener(u32),
}

pub(super) fn wakes(socket_id: u32) -> Option<Wakes> {
    match socket_entry(socket_id)?.state {
        LinuxSocketState::UnixPair { rx, tx, .. } => Some(Wakes::Pair { rx, tx }),
        LinuxSocketState::UnixBound { token } => Some(Wakes::Listener(token)),
        LinuxSocketState::UnixDatagram(own) => Some(Wakes::Pair { rx: own.rx, tx: own.tx }),
        _ => None,
    }
}

fn connection_of(entry: &LinuxSocketEntry) -> Option<u32> {
    match entry.state {
        LinuxSocketState::TcpConnected { tcp_id, .. } | LinuxSocketState::TcpConnectedV6 { tcp_id, .. } => Some(tcp_id),
        _ => None,
    }
}

fn socket_entry(socket_id: u32) -> Option<LinuxSocketEntry> {
    let idx = socket_index(socket_id)?;
    let network = netns::current_id();
    let table = LINUX_SOCKETS.lock();
    // A connected UNIX pair is already a private channel. Its anonymous
    // pipes survive setns without resolving any names in the new stack.
    if table[idx].in_use && (table[idx].network == network
        || matches!(table[idx].state, LinuxSocketState::UnixPair { .. } | LinuxSocketState::UnixDatagram(_)))
    {
        Some(table[idx])
    } else {
        None
    }
}

/// Generation shared by all descriptors of a socket. Unlike a table slot it
/// cannot accidentally identify a later connection after the last close.
pub(super) fn inode(socket_id: u32) -> Option<u64> {
    socket_entry(socket_id).map(|entry| entry.stream_key)
}

pub(super) fn inode_mode(ino: u64) -> Option<u32> {
    LINUX_SOCKETS.lock().iter()
        .find(|s| s.in_use && s.stream_key == ino)
        .map(|s| s.mode as u32)
}

pub(super) fn chmod(socket_id: u32, mode: u64) -> u64 {
    let Some(idx) = socket_index(socket_id) else { return linux_err(EBADF) };
    let uid = crate::task::scheduler::current_thread_linux_ids(true).3;
    let network = netns::current_id();
    let mut table = LINUX_SOCKETS.lock();
    let socket = &mut table[idx];
    if !socket.in_use || socket.network != network { return linux_err(EBADF); }
    if uid != 0 && uid != socket.owner_uid { return linux_err(EPERM); }
    // A named UNIX socket gets a distinct filesystem inode at bind time.
    socket.mode = mode as u16 & 0o777;
    0
}

fn socket_set_state(socket_id: u32, state: LinuxSocketState) -> bool {
    let Some(idx) = socket_index(socket_id) else {
        return false;
    };
    let mut table = LINUX_SOCKETS.lock();
    if !table[idx].in_use {
        return false;
    }
    match state {
        LinuxSocketState::TcpConnected { tcp_id, .. }
        | LinuxSocketState::TcpConnecting { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. }
        | LinuxSocketState::TcpConnectingV6 { tcp_id, .. } => {
            if !stream::configure(tcp_id, table[idx].stream_key, table[idx].tcp_options) {
                return false;
            }
        }
        LinuxSocketState::TcpListener { listener_id, .. } => {
            crate::net::tcp::util::own_by_descriptor(listener_id);
        }
        _ => {}
    }
    table[idx].state = state;
    true
}

fn refresh_tcp_connect(socket_id: u32) -> Result<bool, i32> {
    use crate::net::tcp::ConnectFailure;
    let state = socket_entry(socket_id).ok_or(EBADF)?.state;
    let (tcp_id, connected) = match state {
        LinuxSocketState::TcpConnecting { tcp_id, remote_ip, remote_port } => {
            (tcp_id, LinuxSocketState::TcpConnected { tcp_id, remote_ip, remote_port })
        }
        LinuxSocketState::TcpConnectingV6 { tcp_id, remote_ip, remote_port } => {
            (tcp_id, LinuxSocketState::TcpConnectedV6 { tcp_id, remote_ip, remote_port })
        }
        _ => return Ok(!matches!(state, LinuxSocketState::TcpConnectFailed { .. })),
    };
    crate::net::poll();
    let errno = match crate::net::tcp::connect_result(tcp_id) {
        Ok(true) if socket_set_state(socket_id, connected) => return Ok(true),
        Ok(true) => {
            crate::net::tcp::close(tcp_id);
            return Err(EBADF);
        }
        Ok(false) => return Ok(false),
        Err(ConnectFailure::Refused) => ECONNREFUSED,
        Err(ConnectFailure::NetUnreachable) => ENETUNREACH,
        Err(ConnectFailure::HostUnreachable) => EHOSTUNREACH,
        Err(ConnectFailure::Prohibited) => EACCES,
        Err(ConnectFailure::TimedOut) => ETIMEDOUT,
    };
    let _ = socket_set_state(socket_id, LinuxSocketState::TcpConnectFailed { errno });
    Err(errno)
}

fn socket_update_udp_remote(socket_id: u32, remote_ip: Ipv4Addr, remote_port: u16) -> bool {
    let Some(idx) = socket_index(socket_id) else {
        return false;
    };
    let mut table = LINUX_SOCKETS.lock();
    if !table[idx].in_use {
        return false;
    }
    let local_port = match table[idx].state {
        LinuxSocketState::Udp { local_port, .. } => local_port,
        _ => 0,
    };
    table[idx].state = LinuxSocketState::Udp {
        local_port,
        remote_ip: remote_ip.0,
        remote_port,
        connected: true,
    };
    true
}

fn socket_update_udp_remote_v6(socket_id: u32, remote_ip: Ipv6Addr, remote_port: u16) -> bool {
    let Some(idx) = socket_index(socket_id) else {
        return false;
    };
    let mut table = LINUX_SOCKETS.lock();
    if !table[idx].in_use {
        return false;
    }
    let local_port = match table[idx].state {
        LinuxSocketState::UdpV6 { local_port, .. } => local_port,
        _ => 0,
    };
    table[idx].state = LinuxSocketState::UdpV6 {
        local_port,
        remote_ip: remote_ip.0,
        remote_port,
        connected: true,
    };
    true
}

fn close_socket_state(state: LinuxSocketState) {
    match state {
        LinuxSocketState::Echo { id, .. } => crate::net::namespace::current().close_echo(id),
        LinuxSocketState::UnixBound { token } => unix::release(token),
        LinuxSocketState::UnixDatagram(own) => own.release(),
        LinuxSocketState::UnixPair { rx, tx, .. } => {
            anon_pipe::decref_read(rx);
            anon_pipe::decref_write(tx);
        }
        LinuxSocketState::TcpConnecting { tcp_id, .. } => {
            let _ = crate::net::tcp::close(tcp_id);
        }
        LinuxSocketState::TcpConnectingV6 { tcp_id, .. } => {
            let _ = crate::net::tcp::close(tcp_id);
        }
        LinuxSocketState::TcpConnected { tcp_id, .. } => {
            let _ = crate::net::tcp::close(tcp_id);
        }
        LinuxSocketState::TcpConnectedV6 { tcp_id, .. } => {
            let _ = crate::net::tcp::close(tcp_id);
        }
        LinuxSocketState::TcpListener { listener_id, .. } => {
            let _ = crate::net::tcp::close_listener(listener_id);
        }
        LinuxSocketState::Udp { local_port, .. } if local_port != 0 => {
            crate::net::udp::unbind(local_port);
        }
        LinuxSocketState::UdpV6 { local_port, .. } if local_port != 0 => {
            crate::net::udp::unbind(local_port);
        }
        _ => {}
    }
}

fn set_loopback(up: bool) -> Result<(), i32> {
    use crate::task::{linux_identity::CAP_NET_ADMIN, scheduler};
    let identity = scheduler::current_linux_identity();
    let network = crate::net::namespace::current();
    let allowed = match &identity.scope {
        // The creator of a stack administers it, but no stack around it.
        Some(user) => network.owner == user.id && identity.may_admin_mounts(current_linux_id(true)),
        None => !identity.sealed() && current_linux_id(true) == 0
            && identity.root_effective & CAP_NET_ADMIN != 0,
    };
    if !allowed {
        return Err(EPERM);
    }
    if !network.set_loopback_up(up) { return Err(EPERM); }
    Ok(())
}

pub(super) fn interface_ioctl(fd: u32, request: u64, arg: u64) -> u64 {
    let id = match fd_socket_id(fd) {
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let Some(entry) = socket_entry(id) else { return linux_err(EBADF); };
    if entry.network != netns::current_id() { return linux_err(EPERM); }
    route::interface_ioctl(request, arg)
}

fn fd_socket_id(fd: u32) -> Result<u32, i32> {
    // send(MSG_NOSIGNAL) users retry with write only for an open
    // non-socket. ENOTCONN describes a socket without a peer.
    const ENOTSOCK: i32 = 88;
    match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
        Some(FdKind::LinuxSocket { socket_id }) => {
            socket_entry(socket_id).map(|_| socket_id).ok_or(EBADF)
        }
        Some(_) => Err(ENOTSOCK),
        None => Err(EBADF),
    }
}

fn fd_nonblock(fd: u32) -> bool {
    crate::task::scheduler::current_fd_get(fd)
        .map(|entry| entry.flags.nonblock)
        .unwrap_or(false)
}

fn ensure_udp_bound(socket_id: u32) -> Result<u16, i32> {
    if let Some(LinuxSocketEntry {
        state: LinuxSocketState::Udp { local_port, .. },
        ..
    }) = socket_entry(socket_id)
    {
        if local_port != 0 {
            return Ok(local_port);
        }
    }
    if let Some(LinuxSocketEntry {
        state: LinuxSocketState::UdpV6 { local_port, .. },
        ..
    }) = socket_entry(socket_id)
    {
        if local_port != 0 {
            return Ok(local_port);
        }
    }
    let port = crate::net::udp::bind_ephemeral().ok_or(ENOMEM)?;
    let Some(idx) = socket_index(socket_id) else {
        crate::net::udp::unbind(port);
        return Err(EBADF);
    };
    let mut table = LINUX_SOCKETS.lock();
    if !table[idx].in_use {
        crate::net::udp::unbind(port);
        return Err(EBADF);
    }
    match table[idx].state {
        LinuxSocketState::Udp {
            remote_ip,
            remote_port,
            connected,
            ..
        } => {
            table[idx].state = LinuxSocketState::Udp {
                local_port: port,
                remote_ip,
                remote_port,
                connected,
            };
            Ok(port)
        }
        LinuxSocketState::UdpV6 {
            remote_ip,
            remote_port,
            connected,
            ..
        } => {
            table[idx].state = LinuxSocketState::UdpV6 {
                local_port: port,
                remote_ip,
                remote_port,
                connected,
            };
            Ok(port)
        }
        _ => {
            crate::net::udp::unbind(port);
            Err(EINVAL)
        }
    }
}

fn read_sockaddr_in(addr_ptr: u64, addr_len: u64) -> Result<(Ipv4Addr, u16), i32> {
    let family = datagram::address_family(addr_ptr, addr_len)?;
    if addr_len < 16 {
        return Err(EINVAL);
    }
    if !handlers::helpers::is_user_range_accessible(addr_ptr, 16) {
        return Err(EFAULT);
    }
    if family != AF_INET {
        return Err(EAFNOSUPPORT);
    }
    let port = unsafe {
        u16::from_be_bytes([
            *((addr_ptr + 2) as *const u8),
            *((addr_ptr + 3) as *const u8),
        ])
    };
    let ip = unsafe {
        Ipv4Addr([
            *((addr_ptr + 4) as *const u8),
            *((addr_ptr + 5) as *const u8),
            *((addr_ptr + 6) as *const u8),
            *((addr_ptr + 7) as *const u8),
        ])
    };
    Ok((ip, port))
}

fn sockaddr_in(ip: Ipv4Addr, port: u16) -> [u8; 16] {
    let mut addr = [0; 16];
    addr[..2].copy_from_slice(&(AF_INET as u16).to_ne_bytes());
    addr[2..4].copy_from_slice(&port.to_be_bytes());
    addr[4..8].copy_from_slice(&ip.0);
    addr
}

fn write_sockaddr_in(addr_ptr: u64, addrlen_ptr: u64, ip: Ipv4Addr, port: u16) -> u64 {
    copy_sockaddr(addr_ptr, addrlen_ptr, &sockaddr_in(ip, port)).map_or_else(linux_err, |_| 0)
}

fn read_sockaddr_in6(addr_ptr: u64, addr_len: u64) -> Result<(Ipv6Addr, u16), i32> {
    let family = datagram::address_family(addr_ptr, addr_len)?;
    if addr_len < 28 {
        return Err(EINVAL);
    }
    if !handlers::helpers::is_user_range_accessible(addr_ptr, 28) {
        return Err(EFAULT);
    }
    if family != AF_INET6 {
        return Err(EAFNOSUPPORT);
    }
    let port = unsafe {
        u16::from_be_bytes([
            *((addr_ptr + 2) as *const u8),
            *((addr_ptr + 3) as *const u8),
        ])
    };
    let mut ip = [0u8; 16];
    unsafe {
        core::ptr::copy_nonoverlapping((addr_ptr + 8) as *const u8, ip.as_mut_ptr(), 16);
    }
    Ok((Ipv6Addr(ip), port))
}

fn sockaddr_in6(ip: Ipv6Addr, port: u16) -> [u8; 28] {
    let mut addr = [0; 28];
    addr[..2].copy_from_slice(&(AF_INET6 as u16).to_ne_bytes());
    addr[2..4].copy_from_slice(&port.to_be_bytes());
    addr[8..24].copy_from_slice(&ip.0);
    addr
}

fn write_sockaddr_in6(addr_ptr: u64, addrlen_ptr: u64, ip: Ipv6Addr, port: u16) -> u64 {
    copy_sockaddr(addr_ptr, addrlen_ptr, &sockaddr_in6(ip, port)).map_or_else(linux_err, |_| 0)
}

fn ipv4_mapped_v6(ip: Ipv4Addr) -> Ipv6Addr {
    let mut out = [0u8; 16];
    out[10] = 0xff;
    out[11] = 0xff;
    out[12..16].copy_from_slice(&ip.0);
    Ipv6Addr(out)
}

fn socket_send_iov(fd: u32, msg: &Message, flags: u64, socket_kind: LinuxSocketKind) -> u64 {
    if msg.count == 0 {
        return 0;
    }
    let (name, namelen) = (msg.name, msg.namelen);
    let mut total = 0u64;
    let mut datagram = Vec::new();
    let is_udp = socket_kind == LinuxSocketKind::InetDatagram
        || socket_kind == LinuxSocketKind::Inet6Datagram;
    for idx in 0..msg.count {
        let (base, len) = match msg.vector(idx) {
            Ok(pair) => pair,
            Err(errno) => return if is_udp || total == 0 { linux_err(errno) } else { total },
        };
        if len == 0 {
            continue;
        }
        if is_udp {
            if datagram.len().saturating_add(len as usize) > ipv4_errors::MAX_PAYLOAD {
                if socket_kind != LinuxSocketKind::InetDatagram {
                    return linux_err(90); // EMSGSIZE
                }
                let Ok(id) = fd_socket_id(fd) else { return linux_err(EBADF) };
                let (ip, port) = match udp4_destination(id, name, namelen) {
                    Ok(addr) => addr,
                    Err(errno) => return linux_err(errno),
                };
                return ipv4_errors::too_large(id, ip, port);
            }
            let chunk = match handlers::helpers::copy_user_bytes(base, len as usize, ipv4_errors::MAX_PAYLOAD) {
                Some(chunk) => chunk,
                None => return linux_err(EFAULT),
            };
            datagram.extend_from_slice(&chunk);
            total += len;
        } else {
            let ret = linux_sendto(fd, base, len, flags, 0, 0);
            if (ret as i64) < 0 {
                return if total > 0 { total } else { ret };
            }
            total += ret;
            if ret != len {
                break;
            }
        }
    }
    if is_udp {
        let socket_id = match fd_socket_id(fd) {
            Ok(id) => id,
            Err(errno) => return linux_err(errno),
        };
        let entry = match socket_entry(socket_id) {
            Some(entry) => entry,
            None => return linux_err(EBADF),
        };
        let local_port = match ensure_udp_bound(socket_id) {
            Ok(port) => port,
            Err(errno) => return linux_err(errno),
        };
        let sent = if socket_kind == LinuxSocketKind::Inet6Datagram {
            let (remote_ip, remote_port) = match datagram::destination_v6(&entry, name, namelen) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !datagram::has_route_v6(remote_ip, remote_port) {
                return linux_err(ENETUNREACH);
            }
            datagram::send_v6(remote_ip, local_port, remote_port, &datagram)
        } else {
            let (remote_ip, remote_port) = match udp4_destination(socket_id, name, namelen) {
                Ok(addr) => addr,
                Err(errno) => return linux_err(errno),
            };
            if !udp_has_route(remote_ip, remote_port) {
                return linux_err(ENETUNREACH);
            }
            if let Err(errno) = datagram_options::send(&entry, remote_ip, local_port, remote_port, &datagram) {
                return linux_err(errno);
            }
            true
        };
        if sent {
            crate::task::scheduler::record_net_tx(datagram.len() as u64);
            datagram.len() as u64
        } else {
            linux_err(EAGAIN)
        }
    } else {
        total
    }
}

/// Native endpoints for local LXE services. Reuse Linux path translation,
/// ownership checks, descriptor lifetime and bounded nonblocking streams.
/// Returns a descriptor/byte count or a negative Linux errno.
pub(crate) fn native_unix(op: u64, fd: u32, ptr: u64, len: u64) -> u32 {
    if op == 0 {
        // Descendants of this thread may connect, with `fd` 1 also those of
        // the parent. A detached process has no parent to share with.
        let family = match fd {
            0 => crate::task::scheduler::current_tid(),
            1 => crate::task::scheduler::current_parent_tid(),
            _ => 0,
        };
        if family == 0 { return linux_err(EINVAL) as u32; }
        let new = linux_socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
        if (new as i64) < 0 { return new as u32; }
        let bound = match fd_socket_id(new as u32) {
            Ok(id) => unix::bind(id, ptr, len, Some(family)),
            Err(err) => linux_err(err),
        };
        let rc = if bound == 0 { linux_listen(new as u32, 1) } else { bound };
        if rc != 0 {
            handlers::sys_close(new as u32);
            return rc as u32;
        }
        return new as u32;
    }
    #[cfg(target_arch = "x86_64")]
    if (8..=12).contains(&op) {
        return native_buffer(op, fd, ptr, len) as u32;
    }
    // Shared memory of the program at the other end, see picture_memory.
    #[cfg(target_arch = "x86_64")]
    match op {
        14 => return picture_memory::attach(fd, ptr) as u32,
        15 => return picture_memory::detach(ptr) as u32,
        16 => return wait_for_clients(fd, ptr, len) as u32,
        17 => return picture_memory::is_own_program(fd, ptr != 0) as u32,
        // Only lxed, when nobody can reach the folder, see linux_home.
        19 => {
            if !crate::task::scheduler::current_thread_is_root() {
                return u32::MAX;
            }
            return match crate::fs::vfs::linux_home::give() {
                Ok([folders, left]) => {
                    if ptr != 0 {
                        if !handlers::helpers::is_user_range_writable(ptr, 4) { return handlers::helpers::fs_err(crate::fs::vfs::FsError::InvalidPath); }
                        unsafe { core::ptr::write_unaligned(ptr as *mut u32, folders) };
                    }
                    left.min(i32::MAX as u32)
                }
                Err(e) => handlers::helpers::fs_err(e),
            };
        }
        20 => {
            if !crate::task::scheduler::current_thread_is_root() {
                return u32::MAX;
            }
            let Some(path) = handlers::helpers::read_user_str_safe(ptr) else { return linux_err(EFAULT) as u32 };
            return match crate::fs::vfs::linux_home::before_rename(&alloc::string::String::from(path)) {
                Ok(()) => 0,
                Err(e) => handlers::helpers::fs_err(e),
            };
        }
        18 => return picture_memory::user(fd, ptr != 0).map_or(u32::MAX, u32::from),
        _ => {}
    }
    let Ok(id) = fd_socket_id(fd) else { return linux_err(EBADF) as u32; };
    let Some(entry) = socket_entry(id) else { return linux_err(EBADF) as u32; };
    let result = match (op, entry.state) {
        // Bytes together with descriptors, see NativeMessage.
        #[cfg(target_arch = "x86_64")]
        (6, LinuxSocketState::UnixPair { rx, packet: false, .. }) =>
            rights::receive_native(rx, ptr).unwrap_or_else(linux_err),
        #[cfg(target_arch = "x86_64")]
        (7, LinuxSocketState::UnixPair { tx, packet: false, .. }) =>
            rights::send_native(tx, ptr).unwrap_or_else(linux_err),
        // Bytes to read, or EPIPE when none can come any more.
        (13, LinuxSocketState::UnixPair { rx, packet: false, .. }) => {
            let (ready, closed, _) = anon_pipe::read_status(rx);
            if closed && !ready { linux_err(32) } else { anon_pipe::bytes_available(rx) as u64 }
        }
        (1, LinuxSocketState::UnixBound { token }) if fd_nonblock(fd) => {
            unix::accept(fd, token, 0, 0, SOCK_CLOEXEC | SOCK_NONBLOCK)
        }
        (2, LinuxSocketState::UnixPair { rx, packet: false, .. }) => {
            // Avoid allocating a scratch page on every idle poll.
            let (ready, closed, _) = anon_pipe::read_status(rx);
            if !ready && !closed && len != 0 { linux_err(EAGAIN) }
            else if ready && len > anon_pipe::PIPE_BUF_SIZE as u64 {
                // Bound the temporary allocation by the queued bytes, not
                // the caller-provided length. A short read is valid here.
                let n = len.min(anon_pipe::bytes_available(rx) as u64).min(256 * 1024) as usize;
                if n == 0 { linux_err(EAGAIN) }
                else { pair_read_bounded(rx, ptr, n, true, &mut None) }
            } else { pair_read(rx, ptr, len, true) }
        }
        // Servers outlive their clients: an error, no signal.
        (3, LinuxSocketState::UnixPair { tx, packet: false, .. }) => pair_send(tx, false, ptr, len, true, MSG_NOSIGNAL),
        #[cfg(target_arch = "x86_64")]
        (4, LinuxSocketState::UnixPair { tx, packet: false, .. }) if ptr == 0 => {
            if len == 0 { 0 } else { rights::share_buffer(tx, len, None).unwrap_or_else(linux_err) }
        }
        // Return a private virtual address instead of retaining a sender FD.
        // Zero arguments probe support without sending a descriptor.
        #[cfg(target_arch = "x86_64")]
        (5, LinuxSocketState::UnixPair { tx, packet: false, .. }) => {
            if len == 0 && ptr == 0 { 0 }
            else if ptr == 0 || len > 1024 * 1024 { linux_err(EINVAL) }
            else { rights::share_buffer(tx, len, Some(ptr)).unwrap_or_else(linux_err) }
        }
        _ => linux_err(EINVAL),
    };
    result as u32
}

/// Sleep until one of `count` TCP connections has something to read, at most
/// for some milliseconds.
#[cfg(target_arch = "x86_64")]
fn wait_for_clients(count: u32, ids: u64, ms: u64) -> u64 {
    let mut list = [0u32; 64];
    let Some(list) = list.get_mut(..count as usize).filter(|l| !l.is_empty()) else { return linux_err(EINVAL) };
    if !handlers::helpers::is_user_range_accessible(ids, 4 * count as u64) { return linux_err(EFAULT); }
    for (i, id) in list.iter_mut().enumerate() {
        // SAFETY: checked above. Unaligned addresses are allowed.
        *id = unsafe { core::ptr::read_unaligned((ids as *const u32).add(i)) };
    }
    let hz = crate::arch::hal::timer_frequency_hz() as u64;
    let ticks = (ms.min(1000) * hz / 1000).max(1) as u32;
    crate::net::tcp::wait_readable(list, crate::arch::hal::timer_current_ticks().wrapping_add(ticks));
    0
}

/// The process at the other end of a local socket.
#[cfg(target_arch = "x86_64")]
pub(super) fn unix_peer(fd: u32) -> Option<u32> {
    match socket_entry(fd_socket_id(fd).ok()?)?.state {
        LinuxSocketState::UnixPair { peer, .. } => Some(peer.pid),
        _ => None,
    }
}

/// The user at the other end when it connected.
#[cfg(target_arch = "x86_64")]
pub(super) fn unix_user(fd: u32) -> Option<u16> {
    match socket_entry(fd_socket_id(fd).ok()?)?.state {
        LinuxSocketState::UnixPair { peer, .. } => Some(peer.uid),
        _ => None,
    }
}

/// What a native display server does with descriptors of Linux programs:
/// shared memory and buffers of graphics cards.
#[cfg(target_arch = "x86_64")]
fn native_buffer(op: u64, fd: u32, ptr: u64, len: u64) -> u64 {
    match op {
        // The first card for calculations, for programs that ask for it.
        8 => module_dev::open_render(),
        // Map all of it, readable and writable. The address goes to ptr.
        9 => {
            if !handlers::helpers::is_user_range_writable(ptr, 8) { return linux_err(EFAULT); }
            let base = linux_mmap(0, len, LINUX_PROT_READ | LINUX_PROT_WRITE, LINUX_MAP_SHARED, fd, 0);
            if linux_is_err(base) { return base; }
            if !handlers::helpers::copy_to_user_bytes(ptr, &base.to_ne_bytes(), 8) {
                handlers::sys_munmap64(base, len);
                return linux_err(EFAULT);
            }
            0
        }
        // DMA_BUF_IOCTL_SYNC, waits for the card. ptr has the flags.
        10 => module_dev::ioctl(fd, 0x4008_6200, ptr).unwrap_or(linux_err(EINVAL)),
        // The size of a buffer of a card.
        11 => module_dev::seek(fd, 0, 2).unwrap_or(linux_err(EINVAL)),
        // Wake Linux programs that wait on this word in shared memory.
        12 => process::linux_futex(ptr, 1, i32::MAX as u64, 0, 0, 0, false),
        _ => linux_err(EINVAL),
    }
}

/// Accept a queued IPv4 connection into a fresh application-supplied
/// descriptor. No pending I/O is retained when the queue is empty.
fn accept_into(listener: LinuxSocketState, destination: u32) -> u64 {
    let LinuxSocketState::TcpListener { listener_id, .. } = listener else {
        return linux_err(EINVAL);
    };
    let Ok(id) = fd_socket_id(destination) else { return linux_err(EBADF) };
    let Some(target) = socket_entry(id) else { return linux_err(EBADF) };
    let Some(index) = socket_index(id) else { return linux_err(EBADF) };
    if target.kind != LinuxSocketKind::InetStream || !matches!(target.state, LinuxSocketState::New) {
        return linux_err(EINVAL);
    }
    let (tcp_id, remote_ip, remote_port) = crate::net::tcp::accept(listener_id, 0);
    if tcp_id == u32::MAX {
        return linux_err(EAGAIN);
    }
    // Polling the stack can yield. Revalidate the destination's generation
    // and state before making the connection visible to another thread.
    let mut table = LINUX_SOCKETS.lock();
    let dst = &mut table[index];
    if !dst.in_use || dst.stream_key != target.stream_key || !matches!(dst.state, LinuxSocketState::New)
        || !stream::configure(tcp_id, dst.stream_key, dst.tcp_options)
    {
        drop(table);
        crate::net::tcp::close(tcp_id);
        return linux_err(EINVAL);
    }
    dst.state = LinuxSocketState::TcpConnected { tcp_id, remote_ip: remote_ip.0, remote_port };
    0
}

/// Direct access to the anyOS IPv4 descriptor layer for WXE. Both ABIs
/// use a 16-byte sockaddr_in and a 32-bit address length. Keep protocol
/// restrictions here as well as in the PE process.
pub(crate) fn native_inet(op: u64, fd: u32, [a, b, c, d]: [u64; 4]) -> u64 {
    if op == 23 {
        return match (a, b) {
            (SOCK_STREAM, 0 | IPPROTO_TCP) | (SOCK_DGRAM, 0 | IPPROTO_UDP) =>
                linux_socket(AF_INET, a | SOCK_CLOEXEC, b),
            _ => linux_err(EPROTONOSUPPORT),
        };
    }
    let Ok(socket_id) = fd_socket_id(fd) else { return linux_err(EBADF); };
    let Some(entry) = socket_entry(socket_id) else { return linux_err(EBADF); };
    let tcp = entry.kind == LinuxSocketKind::InetStream;
    if !tcp && (entry.kind != LinuxSocketKind::InetDatagram || entry.protocol == 1) {
        return linux_err(EBADF);
    }
    match op {
        1 if tcp => linux_accept4(fd, a, b, SOCK_CLOEXEC),
        25 if tcp && a <= u32::MAX as u64 => accept_into(entry.state, a as u32),
        2 if matches!(entry.state, LinuxSocketState::New | LinuxSocketState::Udp { local_port: 0, .. }) =>
            linux_bind(fd, a, b),
        3 => {
            if !crate::task::scheduler::current_fd_close_if(fd, FdKind::LinuxSocket { socket_id }) {
                return linux_err(EBADF);
            }
            socket_decref(socket_id);
            0
        }
        4 => linux_connect(fd, a, b),
        5 => linux_getpeername(fd, a, b),
        6 => linux_getsockname(fd, a, b),
        // Restrict WXE to implemented options, four-byte values and times.
        7 if matches!((a, b), (IPPROTO_TCP, TCP_NODELAY)
            | (SOL_SOCKET, SO_KEEPALIVE | SO_ERROR | SO_SNDBUF | SO_RCVBUF | SO_RCVTIMEO | SO_SNDTIMEO)) =>
            linux_getsockopt(fd, a, b, c, d),
        7 if a == SOL_SOCKET && b == SO_REUSEADDR && tcp => linux_getsockopt(fd, a, b, c, d),
        7 if datagram_options::handles(entry.kind, a, b) => linux_getsockopt(fd, a, b, c, d),
        21 if datagram_options::handles(entry.kind, a, b) =>
            datagram_options::configure(socket_id, b, c, d).unwrap_or_else(linux_err),
        21 if a == SOL_SOCKET && matches!(b, SO_REUSEADDR | SO_SNDBUF) =>
            set_tcp_option(socket_id, a, b, c, d).unwrap_or_else(linux_err),
        // Winsock SO_EXCLUSIVEADDRUSE. bind_tcp already permits overlap
        // only if both endpoints opted into reuse. Pin that opt-out under
        // the same socket lock as bind and SO_REUSEADDR changes.
        26 if tcp && a == 0 => entry.exclusive_address as u64,
        26 if tcp && a == 1 => {
            let mut table = LINUX_SOCKETS.lock();
            let Some(index) = socket_index(socket_id) else { return linux_err(EBADF); };
            let socket = &mut table[index];
            if !socket.in_use || socket.stream_key != entry.stream_key {
                return linux_err(EBADF);
            }
            if !matches!(socket.state, LinuxSocketState::New) ||
                (b != 0 && socket.tcp_options.reuse_address) {
                return linux_err(EINVAL);
            }
            socket.exclusive_address = b != 0;
            0
        }
        24 if tcp => set_tcp_keepalive(socket_id, a, b, c).unwrap_or_else(linux_err),
        21 if matches!((a, b), (IPPROTO_TCP, TCP_NODELAY)
            | (SOL_SOCKET, SO_KEEPALIVE | SO_RCVTIMEO | SO_SNDTIMEO)) =>
            linux_setsockopt(fd, a, b, c, d),
        12 => {
            crate::task::scheduler::current_fd_set_nonblock(fd, a != 0);
            0
        }
        0x4004_667f if handlers::helpers::is_user_range_writable(a, 4) =>
            linux_socket_fionread(socket_id, a),
        13 if tcp => linux_listen(fd, a),
        16 | 17 if b <= i32::MAX as u64 => linux_recvfrom(fd, a, b, 0, c, d),
        27 if b <= i32::MAX as u64 => linux_recvfrom(fd, a, b, blocking::MSG_PEEK, c, d),
        18 => {
            if b != 0 { crate::net::poll(); }
            socket_readiness(socket_id, (a & 5) as i16).0 as u64
        }
        19 | 20 if b <= i32::MAX as u64 => linux_sendto(fd, a, b, 0, c, d),
        22 if tcp => linux_shutdown(fd, a),
        _ => linux_err(EINVAL),
    }
}
