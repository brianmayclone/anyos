//! Netlink addressing and read-only NETLINK_ROUTE dumps. Keep a single request on the
//! socket. The bounded reply comes from the same anyOS configuration that
//! services IP traffic, with no host or virtual-machine dependencies.
use super::*;
use crate::{drivers::network, net::types::MacAddr};

pub(super) const AF_NETLINK: u64 = 16;
const EADDRINUSE: i32 = 98;
const RTM_GETLINK: u16 = 18;
const RTM_GETADDR: u16 = 22;
const RTM_NEWLINK: u16 = 16;
const RTM_NEWADDR: u16 = 20;
const NLMSG_DONE: u16 = 3;
const REQUEST_DUMP: u16 = 0x301;
const MULTI: u16 = 2;
const IF_UP: u32 = 1;
const IF_BROADCAST: u32 = 2;
const IF_LOOPBACK: u32 = 8;
const IF_RUNNING: u32 = 64;
const IF_MULTICAST: u32 = 0x1000;
const IF_LOWER_UP: u32 = 0x10000;
const LO: u32 = 1;
const NIC: u32 = 2;

#[derive(Clone, Copy, Default)]
pub(super) struct Route {
    pub port: u32,
    pub groups: u32,
    pub cursor: u64,
    pub raw_read: bool,
    kind: u16,
    family: u8,
    seq: u32,
}

impl Route {
    pub fn readable(self) -> bool {
        self.kind != 0
            || (self.groups != 0 && self.cursor < crate::drivers::hotplug::next_sequence())
    }
}

fn sockaddr(ptr: u64, len: u64) -> Result<(u32, u32), i32> {
    if len < 12 {
        return Err(EINVAL);
    }
    let bytes = handlers::helpers::copy_user_bytes(ptr, 12, 12).ok_or(EFAULT)?;
    if bytes[..2] != (AF_NETLINK as u16).to_le_bytes() {
        return Err(EOPNOTSUPP);
    }
    Ok((
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
    ))
}

pub(super) fn write_addr(ptr: u64, len_ptr: u64, port: u32, groups: u32) -> u64 {
    if ptr == 0 {
        return 0;
    }
    if !handlers::helpers::is_user_range_writable(len_ptr, 4) {
        return linux_err(EFAULT);
    }
    let size = unsafe { (len_ptr as *const u32).read_unaligned() }.min(12) as usize;
    let mut addr = [0u8; 12];
    addr[..2].copy_from_slice(&(AF_NETLINK as u16).to_le_bytes());
    addr[4..8].copy_from_slice(&port.to_le_bytes());
    addr[8..].copy_from_slice(&groups.to_le_bytes());
    if size != 0 && !handlers::helpers::copy_to_user_bytes(ptr, &addr[..size], 12) {
        return linux_err(EFAULT);
    }
    unsafe {
        (len_ptr as *mut u32).write_unaligned(12);
    }
    0
}

pub(super) fn bind(id: u32, ptr: u64, len: u64) -> u64 {
    let (want, groups) = match sockaddr(ptr, len) {
        Ok(addr) => addr,
        Err(err) => return linux_err(err),
    };
    // A nonzero port is unique per route socket, independent of process IDs.
    let Some(index) = socket_index(id) else {
        return linux_err(EBADF);
    };
    let mut table = LINUX_SOCKETS.lock();
    let LinuxSocketState::Route(r) = table[index].state else {
        return linux_err(EBADF);
    };
    let protocol = table[index].protocol;
    if groups != 0 && (protocol != uevent::PROTOCOL || groups & !3 != 0) {
        return linux_err(EOPNOTSUPP);
    }
    if r.port != 0 {
        return linux_err(EINVAL);
    }
    let mut port = if want == 0 { 0x80000000 | id } else { want };
    while table.iter().any(|e| {
        e.protocol == protocol && matches!(e.state, LinuxSocketState::Route(s) if s.port == port)
    }) {
        if want != 0 {
            return linux_err(EADDRINUSE);
        }
        port = port.wrapping_add(1);
    }
    let cursor = if groups != 0 {
        crate::drivers::hotplug::next_sequence()
    } else {
        0
    };
    table[index].state = LinuxSocketState::Route(Route {
        port,
        groups,
        cursor,
        ..r
    });
    0
}

pub(super) fn send(id: u32, ptr: u64, len: u64, dest: u64, dest_len: u64) -> u64 {
    if dest != 0 {
        match sockaddr(dest, dest_len) {
            Ok((0, 0)) => {}
            Ok(_) => return linux_err(EOPNOTSUPP),
            Err(err) => return linux_err(err),
        }
    }
    if !(17..=4096).contains(&len) {
        return linux_err(EINVAL);
    }
    let Some(buf) = handlers::helpers::copy_user_bytes(ptr, 17, 17) else {
        return linux_err(EFAULT);
    };
    let word = |n: usize| u32::from_le_bytes(buf[n..n + 4].try_into().unwrap());
    let kind = u16::from_le_bytes([buf[4], buf[5]]);
    let flags = u16::from_le_bytes([buf[6], buf[7]]);
    if word(0) as u64 != len
        || flags & REQUEST_DUMP != REQUEST_DUMP
        || !matches!(kind, RTM_GETLINK | RTM_GETADDR)
    {
        return linux_err(EOPNOTSUPP);
    }
    let Some(index) = socket_index(id) else {
        return linux_err(EBADF);
    };
    let mut table = LINUX_SOCKETS.lock();
    let LinuxSocketState::Route(r) = &mut table[index].state else {
        return linux_err(EBADF);
    };
    if r.readable() {
        return linux_err(EBUSY);
    }
    if r.port == 0 {
        r.port = 0x80000000 | id;
    }
    r.kind = kind;
    r.family = buf[16];
    r.seq = word(8);
    len
}

pub(super) fn recv(id: u32, ptr: u64, len: u64, flags: u64, src: u64, src_len: u64) -> u64 {
    let Some(index) = socket_index(id) else {
        return linux_err(EBADF);
    };
    let request = {
        let mut table = LINUX_SOCKETS.lock();
        let LinuxSocketState::Route(r) = &mut table[index].state else {
            return linux_err(EBADF);
        };
        if !r.readable() {
            return linux_err(EAGAIN);
        }
        let request = *r;
        if flags & 2 == 0 {
            r.kind = 0;
        } // MSG_PEEK
        request
    };
    let mut dump = Dump {
        bytes: Vec::with_capacity(512),
        request,
    };
    match request.kind {
        RTM_GETLINK => dump.links(),
        RTM_GETADDR => dump.addresses(),
        _ => return linux_err(EINVAL),
    }
    dump.message(NLMSG_DONE, |b| b.extend_from_slice(&0i32.to_le_bytes()));
    let n = dump.bytes.len().min(len as usize);
    if n > 0 && !handlers::helpers::copy_to_user_bytes(ptr, &dump.bytes[..n], 4096) {
        return linux_err(EFAULT);
    }
    let rc = write_addr(src, src_len, 0, 0);
    if rc != 0 {
        return rc;
    }
    if flags & 0x20 != 0 {
        dump.bytes.len() as u64
    } else {
        n as u64
    } // MSG_TRUNC
}

struct Dump {
    bytes: Vec<u8>,
    request: Route,
}

fn attribute(buf: &mut Vec<u8>, kind: u16, data: &[u8]) {
    buf.extend_from_slice(&(4 + data.len() as u16).to_le_bytes());
    buf.extend_from_slice(&kind.to_le_bytes());
    buf.extend_from_slice(data);
    buf.resize((buf.len() + 3) & !3, 0);
}

impl Dump {
    fn message(&mut self, kind: u16, append: impl FnOnce(&mut Vec<u8>)) {
        let start = self.bytes.len();
        self.bytes.extend_from_slice(&[0; 4]);
        self.bytes.extend_from_slice(&kind.to_le_bytes());
        self.bytes.extend_from_slice(&MULTI.to_le_bytes());
        self.bytes
            .extend_from_slice(&self.request.seq.to_le_bytes());
        self.bytes
            .extend_from_slice(&self.request.port.to_le_bytes());
        append(&mut self.bytes);
        let len = (self.bytes.len() - start) as u32;
        self.bytes[start..start + 4].copy_from_slice(&len.to_le_bytes());
    }

    fn link(&mut self, index: u32, kind: u16, flags: u32, name: &[u8], mac: MacAddr) {
        self.message(RTM_NEWLINK, |buf| {
            buf.extend_from_slice(&[0, 0]); // ifinfomsg
            buf.extend_from_slice(&kind.to_le_bytes());
            buf.extend_from_slice(&index.to_le_bytes());
            buf.extend_from_slice(&flags.to_le_bytes());
            buf.extend_from_slice(&[0; 4]);
            attribute(buf, 3, name); // IFLA_IFNAME
            attribute(buf, 1, &mac.0); // IFLA_ADDRESS
        });
    }

    fn links(&mut self) {
        self.link(
            LO,
            772,
            IF_LOOPBACK | IF_UP | IF_RUNNING | IF_LOWER_UP,
            b"lo\0",
            MacAddr::ZERO,
        );
        if let Some(mac) = network::get_mac() {
            let mut flags = IF_BROADCAST | IF_MULTICAST;
            if network::is_enabled() {
                flags |= IF_UP;
            }
            if network::link_up() {
                flags |= IF_RUNNING | IF_LOWER_UP;
            }
            self.link(NIC, 1, flags, b"eth0\0", MacAddr(mac));
        }
    }

    fn address(&mut self, index: u32, ip: &[u8], prefix: u8, scope: u8) {
        let family = if ip.len() == 4 { AF_INET } else { AF_INET6 } as u8;
        if self.request.family != 0 && family != self.request.family {
            return;
        }
        self.message(RTM_NEWADDR, |buf| {
            buf.extend_from_slice(&[family, prefix, 0x80, scope]); // ifaddrmsg, permanent
            buf.extend_from_slice(&index.to_le_bytes());
            attribute(buf, 1, ip); // IFA_ADDRESS
            if family as u64 == AF_INET {
                attribute(buf, 2, ip); // IFA_LOCAL
                if index == NIC {
                    let host = u32::MAX.checked_shr(prefix as u32).unwrap_or(0);
                    let addr = u32::from_be_bytes(ip.try_into().unwrap());
                    attribute(buf, 4, &(addr | host).to_be_bytes()); // IFA_BROADCAST
                }
            }
        });
    }

    fn addresses(&mut self) {
        self.address(LO, &[127, 0, 0, 1], 8, 254);
        self.address(LO, &1u128.to_be_bytes(), 128, 254);
        if !network::is_available() {
            return;
        }
        let cfg = crate::net::config();
        if cfg.ip != Ipv4Addr::ZERO {
            self.address(
                NIC,
                &cfg.ip.0,
                u32::from_be_bytes(cfg.mask.0).leading_ones() as u8,
                0,
            );
        }
        if !cfg.ipv6_link_local.is_unspecified() {
            self.address(NIC, &cfg.ipv6_link_local.0, 64, 253);
        }
        if !cfg.ipv6_addr.is_unspecified() {
            self.address(NIC, &cfg.ipv6_addr.0, cfg.ipv6_prefix_len, 0);
        }
    }
}
