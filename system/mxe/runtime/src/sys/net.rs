//! Sockets. Addresses start with a length byte and a shorter family.
use super::{errno, get, put};
use std::ffi::{c_char, c_int, c_void, CStr};

const INET6: u8 = 30;

fn family_to_linux(f: c_int) -> c_int {
    if f == INET6 as c_int { libc::AF_INET6 } else { f }
}
fn family_to_mac(f: c_int) -> c_int {
    if f == libc::AF_INET6 { INET6 as c_int } else { f }
}

struct Address {
    bytes: [u8; 128],
    len: u32,
}
impl Address {
    unsafe fn from_mac(p: *const u8, len: u32) -> Self {
        let mut a = Address { bytes: [0; 128], len: len.min(128) };
        if !p.is_null() && a.len >= 2 {
            std::ptr::copy_nonoverlapping(p, a.bytes.as_mut_ptr(), a.len as usize);
            let family = family_to_linux(a.bytes[1] as c_int) as u16;
            a.bytes[..2].copy_from_slice(&family.to_le_bytes());
        }
        a
    }
    fn empty() -> Self {
        Address { bytes: [0; 128], len: 128 }
    }
    fn ptr(&mut self) -> *mut libc::sockaddr {
        self.bytes.as_mut_ptr() as *mut _
    }
    unsafe fn to_mac(&mut self, p: *mut u8, len: *mut u32) {
        if p.is_null() || len.is_null() {
            return;
        }
        if self.len >= 2 {
            let family = u16::from_le_bytes([self.bytes[0], self.bytes[1]]);
            self.bytes[0] = self.len as u8;
            self.bytes[1] = family_to_mac(family as c_int) as u8;
        }
        std::ptr::copy_nonoverlapping(self.bytes.as_ptr(), p, self.len.min(*len).min(128) as usize);
        *len = self.len;
    }
}

pub unsafe extern "C" fn socket(family: c_int, kind: c_int, protocol: c_int) -> c_int {
    libc::socket(family_to_linux(family), kind, protocol)
}
pub unsafe extern "C" fn socketpair(family: c_int, kind: c_int, protocol: c_int, out: *mut c_int) -> c_int {
    let r = libc::socketpair(family_to_linux(family), kind, protocol, out);
    // The kernel of anyOS has no local pairs for datagrams. Packets keep the
    // limits of messages as well.
    if r != 0 && family == libc::AF_UNIX && kind == libc::SOCK_DGRAM {
        return libc::socketpair(family, libc::SOCK_SEQPACKET, protocol, out);
    }
    r
}
pub unsafe extern "C" fn bind(fd: c_int, a: *const u8, len: u32) -> c_int {
    let mut a = Address::from_mac(a, len);
    match libc::bind(fd, a.ptr(), a.len) {
        0 => 0,
        r if *libc::__errno_location() != libc::EADDRINUSE || !share_port(fd, &a) => r,
        _ => libc::bind(fd, a.ptr(), a.len),
    }
}
/// All addresses of this computer and a single one may use the same port. For
/// macOS it is enough that the later socket asks for it, Linux wants it of both.
unsafe fn share_port(fd: c_int, a: &Address) -> bool {
    let number = |fd: c_int, name: c_int| {
        let (mut value, mut len): (c_int, u32) = (0, 4);
        (libc::getsockopt(fd, libc::SOL_SOCKET, name, (&raw mut value).cast(), &mut len) == 0).then_some(value)
    };
    let any = |a: &Address| {
        let range = if a.bytes[0] == libc::AF_INET as u8 { 4..8 } else { 8..24 };
        a.bytes[range].iter().all(|b| *b == 0)
    };
    let failed = *libc::__errno_location();
    let mut changed = false;
    if [libc::AF_INET as u8, libc::AF_INET6 as u8].contains(&a.bytes[0]) && number(fd, libc::SO_REUSEADDR) == Some(1) {
        let open = std::fs::read_dir("/proc/self/fd").into_iter().flatten().flatten();
        for other in open.filter_map(|f| f.file_name().to_str()?.parse::<c_int>().ok()).filter(|o| *o != fd) {
            let mut b = Address::empty();
            if number(other, libc::SO_TYPE) == number(fd, libc::SO_TYPE)
                && libc::getsockname(other, b.ptr(), &mut b.len) == 0
                && b.bytes[..4] == a.bytes[..4]
                && any(&b) != any(a)
                && number(other, libc::SO_REUSEADDR) == Some(0)
            {
                changed |= libc::setsockopt(other, libc::SOL_SOCKET, libc::SO_REUSEADDR, (&raw const ON).cast(), 4) == 0;
            }
        }
    }
    *libc::__errno_location() = failed;
    changed
}
static ON: c_int = 1;

/// Linux says of a stream without a connection that it has ended. For macOS
/// there is nothing to report until it is connected.
unsafe fn unconnected(f: &libc::pollfd) -> bool {
    if f.revents & (libc::POLLHUP | libc::POLLIN | libc::POLLERR) != libc::POLLHUP {
        return false;
    }
    let (mut kind, mut len): (c_int, u32) = (0, 4);
    let mut end = libc::pollfd { fd: f.fd, events: libc::POLLRDHUP, revents: 0 };
    libc::getsockopt(f.fd, libc::SOL_SOCKET, libc::SO_TYPE, (&raw mut kind).cast(), &mut len) == 0
        && kind == libc::SOCK_STREAM
        && libc::poll(&mut end, 1, 0) == 1
        && end.revents == libc::POLLHUP
}
pub unsafe extern "C" fn poll(p: *mut libc::pollfd, n: libc::nfds_t, ms: c_int) -> c_int {
    let start = std::time::Instant::now();
    loop {
        let left = if ms < 0 { -1 } else { ms - start.elapsed().as_millis().min(ms as u128) as c_int };
        let mut ready = libc::poll(p, n, left);
        if ready <= 0 {
            return ready;
        }
        let all = std::slice::from_raw_parts_mut(p, n as usize);
        let mut others = all.to_vec();
        for (f, other) in all.iter_mut().zip(&mut others).filter(|(f, _)| f.revents & libc::POLLHUP != 0) {
            if unconnected(f) {
                (f.revents, other.fd) = (0, -1);
                ready -= 1;
            }
        }
        if ready > 0 || left == 0 {
            return ready;
        }
        // Another thread may connect it, so look at all of them again soon.
        if libc::poll(others.as_mut_ptr(), n, if left < 0 { 20 } else { left.min(20) }) < 0 {
            return -1;
        }
    }
}
pub unsafe extern "C" fn connect(fd: c_int, a: *const u8, len: u32) -> c_int {
    let mut a = Address::from_mac(a, len);
    libc::connect(fd, a.ptr(), a.len)
}
macro_rules! returns_address {
    ($($name:ident)*) => { $(
        pub unsafe extern "C" fn $name(fd: c_int, out: *mut u8, len: *mut u32) -> c_int {
            let mut a = Address::empty();
            let r = libc::$name(fd, a.ptr(), &mut a.len);
            if r >= 0 {
                a.to_mac(out, len);
            }
            r
        }
    )* };
}
returns_address!(accept getsockname getpeername);
pub unsafe extern "C" fn getpeereid(fd: c_int, user: *mut u32, group: *mut u32) -> c_int {
    let mut peer = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of_val(&peer) as u32;
    let r = libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut peer).cast(), &mut len);
    // Linux answers for sockets that have no peer, with nobody.
    if r != 0 || peer.uid == u32::MAX {
        return if r != 0 { r } else { errno::fail(libc::ENOTCONN) };
    }
    *user = peer.uid;
    *group = peer.gid;
    0
}

fn message_flags(mac: c_int) -> c_int {
    super::bits(mac as u32, &[
        (0x1, libc::MSG_OOB as u32), (0x2, libc::MSG_PEEK as u32), (0x4, libc::MSG_DONTROUTE as u32),
        (0x8, libc::MSG_EOR as u32), (0x10, libc::MSG_TRUNC as u32), (0x40, libc::MSG_WAITALL as u32),
        (0x80, libc::MSG_DONTWAIT as u32), (0x80000, libc::MSG_NOSIGNAL as u32),
    ]) as c_int
}
/// What a system call of macOS returns: two registers, of which these calls
/// leave the second empty. Chromium looks at it after `send`, for the sake of
/// a macOS that did not, and gives the connection up when something is there.
#[repr(C)]
pub struct Answer(isize, usize);
impl From<isize> for Answer {
    fn from(r: isize) -> Self {
        Self(r, 0)
    }
}

pub unsafe extern "C" fn send(fd: c_int, p: *const c_void, len: usize, flags: c_int) -> Answer {
    libc::send(fd, p, len, message_flags(flags)).into()
}
pub unsafe extern "C" fn recv(fd: c_int, p: *mut c_void, len: usize, flags: c_int) -> Answer {
    libc::recv(fd, p, len, message_flags(flags)).into()
}
pub unsafe extern "C" fn sendto(fd: c_int, p: *const c_void, len: usize, flags: c_int, to: *const u8, to_len: u32) -> Answer {
    if to.is_null() {
        return send(fd, p, len, flags);
    }
    let mut a = Address::from_mac(to, to_len);
    libc::sendto(fd, p, len, message_flags(flags), a.ptr(), a.len).into()
}
pub unsafe extern "C" fn recvfrom(fd: c_int, p: *mut c_void, len: usize, flags: c_int, from: *mut u8, from_len: *mut u32) -> Answer {
    let mut a = Address::empty();
    let r = libc::recvfrom(fd, p, len, message_flags(flags), a.ptr(), &mut a.len);
    if r >= 0 {
        a.to_mac(from, from_len);
    }
    r.into()
}

// Control messages have a 12-byte header and 4-byte alignment on macOS, a
// 16-byte header and 8-byte alignment on Linux.
unsafe fn control_to_linux(p: *const u8, len: usize) -> Vec<u64> {
    let mut out: Vec<u8> = Vec::new();
    let mut at = 0;
    while at + 12 <= len {
        let size = get::<u32>(p, at) as usize;
        if size < 12 || at + size > len {
            break;
        }
        let level: c_int = get(p, at + 4);
        out.extend((size + 4).to_le_bytes());
        out.extend((if level == 0xffff { libc::SOL_SOCKET } else { level }).to_le_bytes());
        out.extend(get::<c_int>(p, at + 8).to_le_bytes());
        out.extend(std::slice::from_raw_parts(p.add(at + 12), size - 12));
        out.resize(out.len().next_multiple_of(8), 0);
        at += (size + 3) & !3;
    }
    out.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect()
}
unsafe fn control_to_mac(native: &[u8], p: *mut u8, room: usize) -> usize {
    let (mut at, mut to) = (0, 0);
    while at + 16 <= native.len() {
        let size = get::<usize>(native.as_ptr(), at);
        if size < 16 || at + size > native.len() || to + size - 4 > room {
            break;
        }
        put(p, to, (size - 4) as u32);
        let level: c_int = get(native.as_ptr(), at + 8);
        put(p, to + 4, if level == libc::SOL_SOCKET { 0xffff } else { level });
        put(p, to + 8, get::<c_int>(native.as_ptr(), at + 12));
        std::ptr::copy_nonoverlapping(native.as_ptr().add(at + 16), p.add(to + 12), size - 16);
        to += size - 4;
        at += size.next_multiple_of(8);
    }
    to
}

pub unsafe extern "C" fn sendmsg(fd: c_int, m: *const u8, flags: c_int) -> Answer {
    let name: *const u8 = get(m, 0);
    let mut address = Address::from_mac(name, get(m, 8));
    let mut control = control_to_linux(get(m, 32), get::<u32>(m, 40) as usize);
    let mut native: libc::msghdr = std::mem::zeroed();
    if !name.is_null() {
        native.msg_name = address.ptr() as *mut c_void;
        native.msg_namelen = address.len;
    }
    native.msg_iov = get(m, 16);
    native.msg_iovlen = get::<c_int>(m, 24) as _;
    if !control.is_empty() {
        native.msg_control = control.as_mut_ptr() as *mut c_void;
        native.msg_controllen = (control.len() * 8) as _;
    }
    libc::sendmsg(fd, &native, message_flags(flags)).into()
}
pub unsafe extern "C" fn recvmsg(fd: c_int, m: *mut u8, flags: c_int) -> Answer {
    let mut address = Address::empty();
    let room = get::<u32>(m, 40) as usize;
    let mut control = vec![0u64; if room == 0 { 0 } else { room / 8 + 4 }];
    let mut native: libc::msghdr = std::mem::zeroed();
    native.msg_name = address.ptr() as *mut c_void;
    native.msg_namelen = address.len;
    native.msg_iov = get(m, 16);
    native.msg_iovlen = get::<c_int>(m, 24) as _;
    native.msg_control = control.as_mut_ptr() as *mut c_void;
    native.msg_controllen = (control.len() * 8) as _;
    let r = libc::recvmsg(fd, &mut native, message_flags(flags));
    if r < 0 {
        return r.into();
    }
    address.len = native.msg_namelen;
    address.to_mac(get(m, 0), m.add(8) as *mut u32);
    let bytes = std::slice::from_raw_parts(control.as_ptr() as *const u8, native.msg_controllen as usize);
    let used = if room == 0 { 0 } else { control_to_mac(bytes, get(m, 32), room) };
    put(m, 40, used as u32);
    let flags = super::bits(native.msg_flags as u32, &[
        (libc::MSG_OOB as u32, 1), (libc::MSG_EOR as u32, 8), (libc::MSG_TRUNC as u32, 0x10), (libc::MSG_CTRUNC as u32, 0x20),
    ]);
    put(m, 44, flags);
    r.into()
}

/// Returns `None` for options that have no effect here.
fn option(level: c_int, name: c_int) -> Result<Option<(c_int, c_int)>, c_int> {
    Ok(Some(match (level, name) {
        (0xffff, n) => (libc::SOL_SOCKET, match n {
            0x4 => libc::SO_REUSEADDR,
            0x8 => libc::SO_KEEPALIVE,
            0x10 => libc::SO_DONTROUTE,
            0x20 => libc::SO_BROADCAST,
            0x80 | 0x1080 => libc::SO_LINGER,
            0x100 => libc::SO_OOBINLINE,
            0x200 => libc::SO_REUSEPORT,
            0x1001 => libc::SO_SNDBUF,
            0x1002 => libc::SO_RCVBUF,
            0x1005 => libc::SO_SNDTIMEO,
            0x1006 => libc::SO_RCVTIMEO,
            0x1007 => libc::SO_ERROR,
            0x1008 => libc::SO_TYPE,
            // SO_NOSIGPIPE is emulated by the caller, water marks are fixed.
            0x1022 | 0x1003 | 0x1004 => return Ok(None),
            _ => return Err(libc::ENOPROTOOPT),
        }),
        (6, n) => (6, match n {
            1 => libc::TCP_NODELAY,
            2 => libc::TCP_MAXSEG,
            4 => libc::TCP_CORK,
            0x10 => libc::TCP_KEEPIDLE,
            0x101 => libc::TCP_KEEPINTVL,
            0x102 => libc::TCP_KEEPCNT,
            _ => return Err(libc::ENOPROTOOPT),
        }),
        (0, n) => (0, match n {
            1 => libc::IP_OPTIONS,
            3 => libc::IP_TOS,
            4 => libc::IP_TTL,
            9 => libc::IP_MULTICAST_IF,
            10 => libc::IP_MULTICAST_TTL,
            11 => libc::IP_MULTICAST_LOOP,
            12 => libc::IP_ADD_MEMBERSHIP,
            13 => libc::IP_DROP_MEMBERSHIP,
            _ => return Err(libc::ENOPROTOOPT),
        }),
        (41, n) => (41, match n {
            4 => libc::IPV6_UNICAST_HOPS,
            9 => libc::IPV6_MULTICAST_IF,
            10 => libc::IPV6_MULTICAST_HOPS,
            11 => libc::IPV6_MULTICAST_LOOP,
            12 => libc::IPV6_ADD_MEMBERSHIP,
            13 => libc::IPV6_DROP_MEMBERSHIP,
            27 => libc::IPV6_V6ONLY,
            _ => return Err(libc::ENOPROTOOPT),
        }),
        _ => return Err(libc::ENOPROTOOPT),
    }))
}
pub unsafe extern "C" fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int {
    match option(level, name) {
        Ok(Some((l, n))) => {
            if l == libc::SOL_SOCKET && (n == libc::SO_SNDTIMEO || n == libc::SO_RCVTIMEO) && len >= 16 {
                let t = super::time::timeval(value as *const u8);
                return libc::setsockopt(fd, l, n, (&raw const t).cast(), 16);
            }
            libc::setsockopt(fd, l, n, value, len)
        }
        Ok(None) => 0,
        Err(e) => errno::fail(e),
    }
}
pub unsafe extern "C" fn getsockopt(fd: c_int, level: c_int, name: c_int, value: *mut c_void, len: *mut u32) -> c_int {
    match option(level, name) {
        Ok(Some((l, n))) => {
            let r = libc::getsockopt(fd, l, n, value, len);
            if r == 0 && l == libc::SOL_SOCKET && n == libc::SO_ERROR && *len >= 4 {
                *(value as *mut c_int) = errno::to_mac(*(value as *mut c_int));
            }
            r
        }
        Ok(None) => {
            if *len >= 4 {
                *(value as *mut c_int) = 0;
                *len = 4;
            }
            0
        }
        Err(e) => errno::fail(e),
    }
}

/// macOS result list, allocated in one block per entry.
#[repr(C)]
pub struct AddrInfo {
    flags: c_int,
    family: c_int,
    kind: c_int,
    protocol: c_int,
    len: u32,
    name: *mut c_char,
    address: *mut u8,
    next: *mut AddrInfo,
}
const EAI: &[(c_int, c_int)] = &[
    (libc::EAI_BADFLAGS, 3), (libc::EAI_NONAME, 8), (libc::EAI_AGAIN, 2), (libc::EAI_FAIL, 4),
    (libc::EAI_FAMILY, 5), (libc::EAI_SOCKTYPE, 10), (libc::EAI_SERVICE, 9), (libc::EAI_MEMORY, 6),
    (libc::EAI_SYSTEM, 11), (libc::EAI_OVERFLOW, 14),
];
const AI: &[(u32, u32)] = &[
    (1, libc::AI_PASSIVE as u32), (2, libc::AI_CANONNAME as u32), (4, libc::AI_NUMERICHOST as u32),
    (0x1000, libc::AI_NUMERICSERV as u32), (0x400, libc::AI_ADDRCONFIG as u32),
    (0x800, libc::AI_V4MAPPED as u32), (0x100, libc::AI_ALL as u32),
];
fn eai(linux: c_int) -> c_int {
    EAI.iter().find(|(l, _)| *l == linux).map_or(linux, |(_, m)| *m)
}
pub unsafe extern "C" fn gai_strerror(mac: c_int) -> *const c_char {
    libc::gai_strerror(EAI.iter().find(|(_, m)| *m == mac).map_or(mac, |(l, _)| *l))
}
/// The one kind of address that reaches other computers, or `AF_UNSPEC` with
/// both or none. IPv6 addresses only for the own link or site do not count.
unsafe fn only_family() -> c_int {
    let (mut list, mut four, mut six) = (std::ptr::null_mut(), false, false);
    if libc::getifaddrs(&mut list) != 0 {
        return libc::AF_UNSPEC;
    }
    let mut at = list;
    while !at.is_null() {
        let i = &*at;
        at = i.ifa_next;
        if i.ifa_addr.is_null() || i.ifa_flags & libc::IFF_LOOPBACK as u32 != 0 || i.ifa_flags & libc::IFF_UP as u32 == 0 {
            continue;
        }
        match (*i.ifa_addr).sa_family as c_int {
            libc::AF_INET => four = true,
            libc::AF_INET6 => {
                let a = (*(i.ifa_addr as *const libc::sockaddr_in6)).sin6_addr.s6_addr;
                six |= !(a[0] == 0xfe && a[1] & 0x80 != 0);
            }
            _ => {}
        }
    }
    libc::freeifaddrs(list);
    match (four, six) {
        (true, false) => libc::AF_INET,
        (false, true) => libc::AF_INET6,
        _ => libc::AF_UNSPEC,
    }
}

pub unsafe extern "C" fn getaddrinfo(host: *const c_char, service: *const c_char, hints: *const AddrInfo, out: *mut *mut AddrInfo) -> c_int {
    let mut native: libc::addrinfo = std::mem::zeroed();
    if !hints.is_null() {
        native.ai_flags = super::bits((*hints).flags as u32, AI) as c_int;
        native.ai_family = family_to_linux((*hints).family);
        native.ai_socktype = (*hints).kind;
        native.ai_protocol = (*hints).protocol;
    }
    // musl looks for the kinds of the network with a connection to this
    // computer, which programs that lock themselves in may not make.
    if native.ai_flags & libc::AI_ADDRCONFIG != 0 {
        native.ai_flags &= !libc::AI_ADDRCONFIG;
        if native.ai_family == libc::AF_UNSPEC && !host.is_null() && CStr::from_ptr(host).to_str().map_or(true, |h| h.parse::<std::net::IpAddr>().is_err()) {
            native.ai_family = only_family();
        }
    }
    let mut list = std::ptr::null_mut();
    let r = libc::getaddrinfo(host, service, &native, &mut list);
    if r != 0 {
        return eai(r);
    }
    let mut tail = out;
    *tail = std::ptr::null_mut();
    let mut at = list;
    while !at.is_null() {
        let a = &*at;
        let mut address = Address::empty();
        address.len = a.ai_addrlen.min(128);
        std::ptr::copy_nonoverlapping(a.ai_addr as *const u8, address.bytes.as_mut_ptr(), address.len as usize);
        let storage = libc::calloc(1, 128) as *mut u8;
        let mut len = 128;
        address.to_mac(storage, &mut len);
        let entry = Box::into_raw(Box::new(AddrInfo {
            flags: super::bits_back(a.ai_flags as u32, AI) as c_int,
            family: family_to_mac(a.ai_family),
            kind: a.ai_socktype,
            protocol: a.ai_protocol,
            len,
            name: if a.ai_canonname.is_null() { std::ptr::null_mut() } else { libc::strdup(a.ai_canonname) },
            address: storage,
            next: std::ptr::null_mut(),
        }));
        *tail = entry;
        tail = &raw mut (*entry).next;
        at = a.ai_next;
    }
    libc::freeaddrinfo(list);
    0
}
pub unsafe extern "C" fn freeaddrinfo(mut list: *mut AddrInfo) {
    while !list.is_null() {
        let entry = Box::from_raw(list);
        libc::free(entry.name.cast());
        libc::free(entry.address.cast());
        list = entry.next;
    }
}
pub unsafe extern "C" fn getnameinfo(a: *const u8, len: u32, host: *mut c_char, host_len: u32, service: *mut c_char, service_len: u32, flags: c_int) -> c_int {
    let mut a = Address::from_mac(a, len);
    let flags = super::bits(flags as u32, &[
        (1, libc::NI_NOFQDN as u32), (2, libc::NI_NUMERICHOST as u32), (4, libc::NI_NAMEREQD as u32),
        (8, libc::NI_NUMERICSERV as u32), (0x10, libc::NI_DGRAM as u32),
    ]);
    eai(libc::getnameinfo(a.ptr(), a.len, host, host_len, service, service_len, flags as c_int))
}
pub unsafe extern "C" fn inet_ntop(family: c_int, a: *const c_void, out: *mut c_char, len: u32) -> *const c_char {
    extern "C" { fn inet_ntop(f: c_int, a: *const c_void, o: *mut c_char, l: u32) -> *const c_char; }
    inet_ntop(family_to_linux(family), a, out, len)
}
pub unsafe extern "C" fn inet_pton(family: c_int, text: *const c_char, out: *mut c_void) -> c_int {
    extern "C" { fn inet_pton(f: c_int, t: *const c_char, o: *mut c_void) -> c_int; }
    inet_pton(family_to_linux(family), text, out)
}

/// Same order of fields on both systems.
#[repr(C)]
pub struct Interface {
    next: *mut Interface,
    name: *mut c_char,
    flags: u32,
    addresses: [*mut u8; 3],
    data: *mut c_void,
}

/// Each entry, its name and its addresses are one piece of memory.
pub unsafe extern "C" fn getifaddrs(out: *mut *mut Interface) -> c_int {
    const ADDRESS: usize = 32;
    let mut list = std::ptr::null_mut();
    if libc::getifaddrs(&mut list) != 0 {
        return -1;
    }
    *out = std::ptr::null_mut();
    let (mut last, mut at) = (out, list);
    while let Some(i) = at.as_ref() {
        at = i.ifa_next;
        let family = i.ifa_addr.as_ref().map_or(0, |a| a.sa_family as c_int);
        let len = match family {
            libc::AF_INET => 16,
            libc::AF_INET6 => 28,
            // Hardware addresses have another form there.
            _ => continue,
        };
        let name = libc::strlen(i.ifa_name) + 1;
        let head = std::mem::size_of::<Interface>();
        let entry = libc::calloc(1, head + 3 * ADDRESS + name) as *mut Interface;
        if entry.is_null() {
            break;
        }
        let bytes = entry as *mut u8;
        (*entry).name = bytes.add(head + 3 * ADDRESS) as *mut c_char;
        std::ptr::copy_nonoverlapping(i.ifa_name, (*entry).name, name);
        (*entry).flags = i.ifa_flags & 0x5b | if i.ifa_flags & 0x1000 != 0 { 0x8000 } else { 0 };
        for (n, from) in [i.ifa_addr, i.ifa_netmask, i.ifa_ifu].into_iter().enumerate() {
            if from.is_null() || (*from).sa_family as c_int != family {
                continue;
            }
            let mut a = Address { bytes: [0; 128], len };
            std::ptr::copy_nonoverlapping(from as *const u8, a.bytes.as_mut_ptr(), len as usize);
            let to = bytes.add(head + n * ADDRESS);
            a.to_mac(to, &mut (ADDRESS as u32));
            (*entry).addresses[n] = to;
        }
        *last = entry;
        last = &raw mut (*entry).next;
    }
    libc::freeifaddrs(list);
    0
}
pub unsafe extern "C" fn freeifaddrs(mut list: *mut Interface) {
    while !list.is_null() {
        let next = (*list).next;
        libc::free(list as *mut c_void);
        list = next;
    }
}
pub static ANY6: [u8; 16] = [0; 16];
