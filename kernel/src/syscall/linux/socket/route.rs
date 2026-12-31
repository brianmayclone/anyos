//! NETLINK_ROUTE snapshots and native primary interface changes.
//! Each socket has one pending dump and a cursor shared by duplicate fds.
use super::*;
use crate::net::changes::{self, Change, Link, Topic};
use crate::{drivers::network, net::types::MacAddr};

pub(super) const AF_NETLINK: u64 = 16;
const EADDRINUSE: i32 = 98;
const RTM_GETLINK: u16 = 18;
const RTM_GETADDR: u16 = 22;
const RTM_NEWLINK: u16 = 16;
const RTM_NEWADDR: u16 = 20;
const RTM_DELADDR: u16 = 21;
const RTMGRP_LINK: u32 = 1;
// RTMGRP_NOTIFY is a separate legacy membership. Link and address
// messages go only to their specific groups.
const RTMGRP_NOTIFY: u32 = 2;
const RTMGRP_IPV4_IFADDR: u32 = 0x10;
const RTMGRP_IPV6_IFADDR: u32 = 0x100;
const ENOBUFS: i32 = 105;
const MSG_PEEK: u64 = 2;
const MSG_TRUNC: u64 = 0x20;
const MSG_DONTWAIT: u64 = 0x40;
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

fn link_flags(link: Option<Link>) -> u32 {
    if let Some(link) = link {
        let mut flags = IF_BROADCAST | IF_MULTICAST;
        if link.enabled { flags |= IF_UP; }
        if link.carrier { flags |= IF_RUNNING | IF_LOWER_UP; }
        flags
    } else if crate::net::namespace::current().loopback_up() {
        IF_LOOPBACK | IF_UP | IF_RUNNING | IF_LOWER_UP
    } else {
        IF_LOOPBACK
    }
}

fn sockaddr_v4(bytes: &mut [u8], ip: [u8; 4]) {
    bytes[..2].copy_from_slice(&2u16.to_ne_bytes());
    bytes[4..8].copy_from_slice(&ip);
}

/// SIOCGIFCONF lists only IPv4 addresses. The query with a null buffer
/// returns the required byte count. Never emit a partial ifreq.
fn ifconf(arg: u64) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    let (header, stride) = if compat32() { (8, 32) } else { (16, 40) };
    let Some(req) = copy_user_bytes(arg, header, 16) else { return linux_err(EFAULT); };
    let len = i32::from_ne_bytes(req[..4].try_into().unwrap()).max(0) as usize;
    let buf = if header == 8 {
        u32::from_ne_bytes(req[4..].try_into().unwrap()) as u64
    } else {
        u64::from_ne_bytes(req[8..].try_into().unwrap())
    };
    let mut records = [0u8; 80];
    records[..2].copy_from_slice(b"lo");
    sockaddr_v4(&mut records[16..], [127, 0, 0, 1]);
    let mut used = stride;
    if netns::current_id() == 0 && network::is_available() {
        let ip = crate::net::namespace::current().config().ip;
        if ip != Ipv4Addr::ZERO {
            records[stride..stride + 4].copy_from_slice(b"eth0");
            sockaddr_v4(&mut records[stride + 16..], ip.0);
            used += stride;
        }
    }
    if buf != 0 {
        used = used.min(len / stride * stride);
        if used > 0 && !copy_to_user_bytes(buf, &records[..used], records.len()) {
            return linux_err(EFAULT);
        }
    }
    if copy_to_user_bytes(arg, &(used as i32).to_ne_bytes(), 4) { 0 } else { linux_err(EFAULT) }
}

pub(super) fn interface_ioctl(request: u64, arg: u64) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    if request == 0x8912 { return ifconf(arg); }
    let size = match request {
        0x8910 => 20, // SIOCGIFNAME
        0x8914 => 18, // SIOCSIFFLAGS
        _ => 16,
    };
    let Some(req) = copy_user_bytes(arg, size, 20) else { return linux_err(EFAULT); };
    let index = if request == 0x8910 {
        u32::from_ne_bytes(req[16..].try_into().unwrap())
    } else if req.starts_with(b"lo\0") {
        LO
    } else if req.starts_with(b"eth0\0") {
        NIC
    } else {
        return linux_err(ENODEV);
    };
    if request == 0x8914 {
        if index != LO { return linux_err(ENODEV); }
        let flags = u16::from_ne_bytes(req[16..].try_into().unwrap()) as u32;
        if flags & !(IF_UP | IF_LOOPBACK | IF_RUNNING) != 0 { return linux_err(EOPNOTSUPP); }
        return super::set_loopback(flags & IF_UP != 0).map_or_else(linux_err, |_| 0);
    }
    let link = match index {
        LO => None,
        NIC if netns::current_id() == 0 => {
            let Some(link) = changes::sample_link() else { return linux_err(ENODEV); };
            Some(link)
        }
        _ => return linux_err(ENODEV),
    };
    let mut data = [0u8; 16];
    let len = match request {
        0x8910 => {
            if index == LO { data[..2].copy_from_slice(b"lo"); }
            else { data[..4].copy_from_slice(b"eth0"); }
            16
        }
        0x8913 => { // SIOCGIFFLAGS
            data[..2].copy_from_slice(&(link_flags(link) as u16).to_ne_bytes());
            2
        }
        0x8915 | 0x8919 | 0x891b => {
            let (ip, mask) = if index == LO {
                ([127, 0, 0, 1], [255, 0, 0, 0])
            } else {
                let cfg = crate::net::namespace::current().config();
                if cfg.ip == Ipv4Addr::ZERO { return linux_err(99); } // EADDRNOTAVAIL
                (cfg.ip.0, cfg.mask.0)
            };
            let address = match request {
                0x8915 => ip, // SIOCGIFADDR
                0x891b => mask, // SIOCGIFNETMASK
                _ if index == LO => [0; 4],
                _ => core::array::from_fn(|i| ip[i] | !mask[i]), // SIOCGIFBRDADDR
            };
            sockaddr_v4(&mut data, address);
            16
        }
        0x8927 => { // SIOCGIFHWADDR
            if let Some(link) = link {
                data[..2].copy_from_slice(&1u16.to_ne_bytes());
                data[2..8].copy_from_slice(&link.mac);
            } else {
                data[..2].copy_from_slice(&772u16.to_ne_bytes());
            }
            16
        }
        0x8933 => { // SIOCGIFINDEX
            data[..4].copy_from_slice(&index.to_ne_bytes());
            4
        }
        _ => return linux_err(ENOTTY),
    };
    let dst = if request == 0x8910 { arg } else { arg + 16 };
    if copy_to_user_bytes(dst, &data[..len], 16) { 0 } else { linux_err(EFAULT) }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Route {
    pub port: u32,
    pub groups: u32,
    pub cursor: u64,
    pub raw_read: bool,
    /// Opened as SOCK_RAW. Both kinds work alike, only SO_TYPE tells them apart.
    pub raw: bool,
    kind: u16,
    single: bool,
    ack: Option<[u8; 16]>,
    family: u8,
    seq: u32,
    dumps: u64,
}

fn group(topic: Topic) -> u32 {
    match topic {
        Topic::Link => RTMGRP_LINK,
        Topic::Ipv4 => RTMGRP_IPV4_IFADDR,
        Topic::Ipv6 => RTMGRP_IPV6_IFADDR,
    }
}

impl Route {
    fn notification(&self) -> Result<Option<(Change, u64)>, u64> {
        changes::read(self.cursor, |topic| self.groups & group(topic) != 0)
    }

    pub fn readiness(self, protocol: u16) -> (bool, u64) {
        let latest = if self.groups == 0 || netns::current_id() != 0 {
            0
        } else if protocol == uevent::PROTOCOL {
            crate::drivers::hotplug::next_sequence()
        } else {
            if self.groups & RTMGRP_LINK != 0 {
                changes::poll_link();
            }
            changes::latest(|topic| self.groups & group(topic) != 0)
        };
        // Rearm EPOLLET on a new producer event even if the application
        // drained the previous reply between epoll_wait calls.
        (
            self.kind != 0 || self.cursor < latest,
            latest.wrapping_add(self.dumps),
        )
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

// Explicit bind and implicit bind at the first send share a port space
// for one protocol. Port zero is reserved for the kernel. The first socket
// of a process gets its PID, which programs expect in replies.
fn allocate_port(
    table: &[LinuxSocketEntry],
    id: u32,
    protocol: u16,
    want: u32,
    pid: u32,
) -> Result<u32, i32> {
    let taken = |port: u32| table.iter().any(|e| {
        e.network == table[id as usize - 1].network && e.protocol == protocol && matches!(e.state, LinuxSocketState::Route(s) if s.port == port)
    });
    if want == 0 && pid != 0 && !taken(pid) {
        return Ok(pid);
    }
    let mut port = if want == 0 { 0x80000000 | id } else { want };
    while taken(port) {
        if want != 0 {
            return Err(EADDRINUSE);
        }
        port = port.wrapping_add(1);
    }
    Ok(port)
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
    let pid = crate::task::scheduler::linux_pid_visible(crate::task::scheduler::linux_process_id());
    let isolated = netns::current_id() != 0;
    if !isolated && groups & RTMGRP_LINK != 0 && socket_entry(id).is_some_and(|e| e.protocol == 0) {
        changes::sample_link();
    }
    let mut table = LINUX_SOCKETS.lock();
    let LinuxSocketState::Route(r) = table[index].state else {
        return linux_err(EBADF);
    };
    let protocol = table[index].protocol;
    let allowed = match protocol {
        uevent::PROTOCOL => 3,
        0 => RTMGRP_LINK | RTMGRP_NOTIFY | RTMGRP_IPV4_IFADDR | RTMGRP_IPV6_IFADDR,
        _ => 0,
    };
    if groups & !allowed != 0 {
        return linux_err(EOPNOTSUPP);
    }
    if r.port != 0 {
        return linux_err(EINVAL);
    }
    let port = match allocate_port(&*table, id, protocol, want, pid) {
        Ok(port) => port,
        Err(errno) => return linux_err(errno),
    };
    // Loopback has no physical link or NIC address notifications.
    let cursor = match (groups, protocol) {
        _ if isolated => 0,
        (0, _) => 0,
        (_, uevent::PROTOCOL) => crate::drivers::hotplug::next_sequence(),
        _ => changes::next_sequence(),
    };
    table[index].state = LinuxSocketState::Route(Route {
        port,
        groups,
        cursor,
        ..r
    });
    drop(table);
    wakes::changed(id);
    0
}

// A single link query may select the same interface by index or by
// IFLA_IFNAME. Reject conflicting selectors and unsupported filters.
fn loopback_query(buf: &[u8], index: u32) -> bool {
    if index > LO {
        return false;
    }
    let mut attrs = &buf[32..];
    let mut named = false;
    while attrs.len() >= 4 {
        let size = u16::from_le_bytes([attrs[0], attrs[1]]) as usize;
        let padded = (size + 3) & !3;
        if size < 4 || padded > attrs.len() {
            return false;
        }
        match u16::from_le_bytes([attrs[2], attrs[3]]) {
            3 if &attrs[4..size] == b"lo\0" && !named => named = true,
            29 if size == 8 => {} // IFLA_EXT_MASK requests optional details
            _ => return false,
        }
        attrs = &attrs[padded..];
    }
    attrs.is_empty() && (index == LO || named)
}

/// Whether an RTM_NEWADDR message names 127.0.0.1/8 on the loopback only.
fn loopback_address(buf: &[u8]) -> bool {
    if buf.len() < 24 || buf[16] != 2 || buf[17] != 8 || buf[20..24] != LO.to_le_bytes() {
        return false;
    }
    let mut attrs = &buf[24..];
    let mut local = false;
    while attrs.len() >= 4 {
        let size = u16::from_le_bytes([attrs[0], attrs[1]]) as usize;
        let kind = u16::from_le_bytes([attrs[2], attrs[3]]);
        // IFA_ADDRESS and IFA_LOCAL.
        if size != 8 || attrs.len() < 8 || !matches!(kind, 1 | 2) || attrs[4..8] != [127, 0, 0, 1] {
            return false;
        }
        local |= kind == 2;
        attrs = &attrs[8..];
    }
    local && attrs.is_empty()
}

pub(super) const AUDIT: u16 = 9;

/// NETLINK_AUDIT user records only. Use kernel credentials for the
/// sender and keep each record on one line. Only accepted writes may
/// request an acknowledgement. No control commands or subscriptions.
fn audit_user(id: u32, key: u64, kind: u16, flags: u16, buf: &[u8]) -> u64 {
    let data = &buf[16..];
    use crate::task::{linux_identity::CAP_AUDIT_WRITE, scheduler};
    if !scheduler::linux_capable(CAP_AUDIT_WRITE) {
        return linux_err(EPERM);
    }
    if !matches!(kind, 1005 | 1100..=1199 | 2100..=2999) || !matches!(flags, 0 | 1 | 5) {
        return linux_err(EOPNOTSUPP);
    }
    // libaudit pads the terminated text to a multiple of four bytes.
    let end = data.iter().rposition(|&c| c != 0).map_or(0, |last| last + 1);
    let text = &data[..end];
    if text.is_empty() || text.len() > 512 || !text.iter().all(|c| (32..=126).contains(c)) {
        return linux_err(EINVAL);
    }
    // libaudit requests NLM_F_REQUEST | NLM_F_ACK. Claim the reply
    // slot before logging, so an EBUSY retry cannot duplicate a record.
    if flags == 5 {
        let result = queue_reply(id, key, AUDIT, buf, kind, true, true);
        if result != buf.len() as u64 {
            return result;
        }
    }
    crate::serial_println!("LXE audit user pid={} uid={} type={} msg={:?}",
        scheduler::linux_process_id(), scheduler::current_thread_uid(), kind,
        core::str::from_utf8(text).unwrap());
    (data.len() + 16) as u64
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
    let Some(buf) = handlers::helpers::copy_user_bytes(ptr, len as usize, 4096) else {
        return linux_err(EFAULT);
    };
    let word = |n: usize| u32::from_le_bytes(buf[n..n + 4].try_into().unwrap());
    let kind = u16::from_le_bytes([buf[4], buf[5]]);
    let flags = u16::from_le_bytes([buf[6], buf[7]]);
    if word(0) as u64 != len {
        return linux_err(EINVAL);
    }
    let Some(entry) = socket_entry(id) else { return linux_err(EBADF); };
    if entry.protocol == AUDIT {
        return audit_user(id, entry.stream_key, kind, flags, &buf);
    }
    // A confined program reads the list and changes nothing, whoever it runs as.
    if !matches!(kind, RTM_GETLINK | RTM_GETADDR) && crate::task::confinement::current().is_some() {
        return linux_err(EPERM);
    }
    let mut single = flags == 1 || flags == 5; // NLM_F_REQUEST, optional NLM_F_ACK
    if kind == RTM_NEWADDR && flags & !0x600 == 5 {
        // NLM_F_CREATE and NLM_F_EXCL. A private loopback always has its
        // address, so there is nothing to add.
        if !loopback_address(&buf) || netns::current_id() == 0 { return linux_err(EOPNOTSUPP); }
        let up = crate::net::namespace::current().loopback_up();
        if let Err(errno) = super::set_loopback(up) { return linux_err(errno); }
        single = true;
    } else if single && len >= 32 {
        match kind {
            RTM_GETLINK if loopback_query(&buf, word(20)) => {}
            // Only bring up an existing private loopback. Link creation
            // and physical interface changes use different operations.
            RTM_NEWLINK if len == 32 && word(20) == LO && word(24) == IF_UP
                && word(28) == IF_UP && netns::current_id() != 0 => {
                if let Err(errno) = super::set_loopback(true) { return linux_err(errno); }
                if flags == 1 {
                    return len;
                }
            }
            _ => return linux_err(EOPNOTSUPP),
        }
    } else if flags & REQUEST_DUMP != REQUEST_DUMP || !matches!(kind, RTM_GETLINK | RTM_GETADDR) {
        return linux_err(EOPNOTSUPP);
    }
    queue_reply(id, entry.stream_key, 0, &buf, kind, single, single && flags & 4 != 0)
}

fn queue_reply(id: u32, key: u64, protocol: u16, buf: &[u8], kind: u16, single: bool, ack: bool) -> u64 {
    let Some(index) = socket_index(id) else {
        return linux_err(EBADF);
    };
    let pid = crate::task::scheduler::linux_pid_visible(crate::task::scheduler::linux_process_id());
    let mut table = LINUX_SOCKETS.lock();
    if table[index].protocol != protocol || table[index].stream_key != key {
        return linux_err(EBADF);
    }
    let LinuxSocketState::Route(mut r) = table[index].state else {
        return linux_err(EBADF);
    };
    if r.kind != 0 {
        return linux_err(EBUSY);
    }
    if r.port == 0 {
        r.port = match allocate_port(&*table, id, protocol, 0, pid) {
            Ok(port) => port,
            Err(errno) => return linux_err(errno),
        };
    }
    r.dumps = r.dumps.wrapping_add(1);
    r.kind = kind;
    r.single = single;
    r.ack = ack.then(|| buf[..16].try_into().unwrap());
    r.family = buf[16];
    r.seq = u32::from_le_bytes(buf[8..12].try_into().unwrap());
    table[index].state = LinuxSocketState::Route(r);
    drop(table);
    wakes::changed(id);
    buf.len() as u64
}

// Claim a single message under the socket lock. Sampling the NIC, waiting,
// constructing the message and writing user memory are all done outside it.
fn receive_one(id: u32, key: u64, peek: bool) -> Result<(Route, Option<Change>), i32> {
    let index = socket_index(id).ok_or(EBADF)?;
    let mut sockets = LINUX_SOCKETS.lock();
    let entry = &mut sockets[index];
    if !matches!(entry.protocol, 0 | AUDIT) || entry.stream_key != key {
        return Err(EBADF);
    }
    let LinuxSocketState::Route(r) = &mut entry.state else {
        return Err(EBADF);
    };
    if r.kind != 0 {
        let request = *r;
        if !peek {
            r.kind = 0;
        }
        return Ok((request, None));
    }
    if entry.network != 0 || r.groups == 0 {
        return Err(EAGAIN);
    }
    match r.notification() {
        Ok(Some((change, next))) => {
            if !peek {
                r.cursor = next;
            }
            // Multicast sender, sequence and family filter are independent of
            // the last RTM_GET* request submitted by this socket.
            Ok((Route::default(), Some(change)))
        }
        Ok(None) => Err(EAGAIN),
        Err(first) => {
            r.cursor = first;
            Err(ENOBUFS)
        }
    }
}

pub(super) fn recv(
    fd: u32,
    id: u32,
    ptr: u64,
    len: u64,
    flags: u64,
    src: u64,
    src_len: u64,
    msg: Option<&Message>,
) -> u64 {
    let Some(entry) = socket_entry(id) else {
        return linux_err(EBADF);
    };
    let LinuxSocketState::Route(route) = entry.state else {
        return linux_err(EBADF);
    };
    let nonblock = flags & MSG_DONTWAIT != 0 || fd_nonblock(fd);
    let (request, change) = loop {
        if entry.network == 0 && route.groups & RTMGRP_LINK != 0 {
            changes::poll_link();
        }
        match receive_one(id, entry.stream_key, flags & MSG_PEEK != 0) {
            Ok(reply) => break reply,
            Err(EAGAIN) if !nonblock => {
                if crate::task::scheduler::current_signal_interrupts_io() {
                    return linux_err(EINTR);
                }
                crate::net::wait_for_poll_progress();
            }
            Err(errno) => return linux_err(errno),
        }
    };
    let mut dump = Dump {
        bytes: Vec::with_capacity(512),
        request,
    };
    let sender_group = if let Some(change) = change {
        match change {
            Change::Link(link) => dump.nic(link),
            Change::Ipv4 { ip, prefix, added } => dump.address(NIC, &ip.0, prefix, 0, added),
            Change::Ipv6 { ip, prefix, added } => dump.address(NIC, &ip.0, prefix, 0, added),
        }
        group(change.topic())
    } else {
        match request.kind {
            _ if entry.protocol == AUDIT && request.ack.is_some() => {}
            RTM_GETLINK => dump.links(),
            RTM_NEWLINK | RTM_NEWADDR if request.single => {}
            RTM_GETADDR => dump.addresses(),
            _ => return linux_err(EINVAL),
        }
        if let Some(header) = request.ack {
            dump.message(2, |b| { // NLMSG_ERROR with zero errno acknowledges success
                b.extend_from_slice(&0i32.to_le_bytes());
                b.extend_from_slice(&header);
            });
        } else if !request.single {
            dump.message(NLMSG_DONE, |b| b.extend_from_slice(&0i32.to_le_bytes()));
        }
        0
    };
    let mut n = 0;
    for i in 0..msg.map_or(1, |m| m.count) {
        let (base, size) = match msg {
            None => (ptr, len),
            Some(m) => match m.vector(i) {
                Ok(pair) => pair,
                Err(errno) => return linux_err(errno),
            },
        };
        let end = n + (dump.bytes.len() - n).min(size as usize);
        if end > n && !handlers::helpers::copy_to_user_bytes(base, &dump.bytes[n..end], 4096) {
            return linux_err(EFAULT);
        }
        n = end;
        if n == dump.bytes.len() {
            break;
        }
    }
    let rc = write_addr(src, src_len, 0, sender_group);
    if rc != 0 {
        return rc;
    }
    if let Some(msg) = msg {
        let out_flags = if n < dump.bytes.len() {
            MSG_TRUNC as u32
        } else {
            0
        };
        if let Err(errno) = msg.finish(0, out_flags) {
            return linux_err(errno);
        }
    }
    if flags & MSG_TRUNC != 0 {
        dump.bytes.len() as u64
    } else {
        n as u64
    }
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
        let flags = if self.request.kind == 0 || self.request.single { 0 } else { MULTI };
        self.bytes.extend_from_slice(&flags.to_le_bytes());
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
            link_flags(None),
            b"lo\0",
            MacAddr::ZERO,
        );
        if self.request.single || netns::current_id() != 0 {
            return;
        }
        if let Some(link) = changes::sample_link() {
            self.nic(link);
        }
    }

    fn nic(&mut self, link: Link) {
        self.link(NIC, 1, link_flags(Some(link)), b"eth0\0", MacAddr(link.mac));
    }

    fn address(&mut self, index: u32, ip: &[u8], prefix: u8, scope: u8, added: bool) {
        let family = if ip.len() == 4 { AF_INET } else { AF_INET6 } as u8;
        if self.request.family != 0 && family != self.request.family {
            return;
        }
        self.message(if added { RTM_NEWADDR } else { RTM_DELADDR }, |buf| {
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
        self.address(LO, &[127, 0, 0, 1], 8, 254, true);
        self.address(LO, &1u128.to_be_bytes(), 128, 254, true);
        if netns::current_id() != 0 || !network::is_available() {
            return;
        }
        let cfg = crate::net::namespace::current().config();
        if cfg.ip != Ipv4Addr::ZERO {
            self.address(
                NIC,
                &cfg.ip.0,
                u32::from_be_bytes(cfg.mask.0).leading_ones() as u8,
                0,
                true,
            );
        }
        if !cfg.ipv6_link_local.is_unspecified() {
            self.address(NIC, &cfg.ipv6_link_local.0, 64, 253, true);
        }
        if !cfg.ipv6_addr.is_unspecified() {
            self.address(NIC, &cfg.ipv6_addr.0, cfg.ipv6_prefix_len, 0, true);
        }
    }
}
