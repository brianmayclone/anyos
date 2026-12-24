//! Ports that programs publish by name. The other processes of the user find
//! such a port at a socket that has this name.
use super::{codes::*, new_port, space, wire, Space, HEADER, MAKE_SEND};
use std::ffi::{c_char, c_int, CStr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const NOT_PRIVILEGED: c_int = 1100;
const UNKNOWN_SERVICE: c_int = 1102;
const SERVICE_ACTIVE: c_int = 1103;
pub static mut BOOTSTRAP: u32 = 0x303;

/// Names of services can be longer than an address.
fn address(name: &[u8]) -> (libc::sockaddr_un, u32) {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in name {
        hash = (hash ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    let tail = &name[name.len().saturating_sub(48)..];
    let mut text = format!("mxe-port/{}/{hash:016x}/", unsafe { libc::getuid() }).into_bytes();
    text.extend_from_slice(tail);
    let mut a: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    a.sun_family = libc::AF_UNIX as u16;
    for (to, from) in a.sun_path[1..].iter_mut().zip(&text) {
        *to = *from as c_char;
    }
    (a, (3 + text.len()) as u32)
}
fn socket(blocking: bool) -> Option<OwnedFd> {
    let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC | if blocking { 0 } else { libc::SOCK_NONBLOCK };
    let fd = unsafe { libc::socket(libc::AF_UNIX, kind, 0) };
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
}
fn same_user(fd: &OwnedFd) -> bool {
    let mut who = libc::ucred { pid: 0, uid: u32::MAX, gid: 0 };
    let mut size = std::mem::size_of_val(&who) as u32;
    unsafe {
        libc::getsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut who).cast(), &mut size) == 0 && who.uid == libc::getuid()
    }
}
/// A message that brings a send right, as answer to someone who asks.
pub fn answer(s: &mut Space, name: &[u8], listener: c_int) {
    let fd = unsafe { libc::accept4(listener, std::ptr::null_mut(), std::ptr::null_mut(), libc::SOCK_CLOEXEC) };
    if fd < 0 {
        return;
    }
    let peer = unsafe { OwnedFd::from_raw_fd(fd) };
    let Some(port) = s.services.get(name).copied().filter(|_| same_user(&peer)) else { return };
    let mut message = [0u8; HEADER];
    unsafe {
        super::super::put(message.as_mut_ptr(), 0, MAKE_SEND << 8);
        super::super::put(message.as_mut_ptr(), 4, HEADER as u32);
        super::super::put(message.as_mut_ptr(), 12, port);
    }
    if let Some(p) = s.encode(&message, 0) {
        p.send(&peer);
    }
}
fn publish(s: &mut Space, name: Vec<u8>, port: u32) -> c_int {
    let Some(fd) = socket(false) else { return NOT_PRIVILEGED };
    let (a, size) = address(&name);
    if unsafe { libc::bind(fd.as_raw_fd(), (&raw const a).cast(), size) != 0 || libc::listen(fd.as_raw_fd(), 16) != 0 } {
        return SERVICE_ACTIVE;
    }
    // The list of services has a send right too.
    if let Some(p) = s.ports.get_mut(&port) {
        p.sends += 1;
    }
    s.services.insert(name.clone(), port);
    s.publish(name, fd);
    SUCCESS
}

pub unsafe extern "C" fn bootstrap_check_in(_port: u32, name: *const c_char, out: *mut u32) -> c_int {
    let mut s = space();
    let port = s.add(new_port(5));
    let r = publish(&mut s, CStr::from_ptr(name).to_bytes().to_vec(), port);
    if r != SUCCESS {
        s.remove(port);
        return r;
    }
    *out = port;
    SUCCESS
}
pub unsafe extern "C" fn bootstrap_register(_port: u32, name: *const c_char, service: u32) -> c_int {
    let (mut s, name) = (space(), CStr::from_ptr(name).to_bytes().to_vec());
    if s.services.contains_key(&name) {
        s.services.insert(name, service);
        return SUCCESS;
    }
    publish(&mut s, name, service)
}
/// Services found before the process gave up its rights, each with a right
/// that is never returned.
static KEPT: std::sync::Mutex<Vec<(Vec<u8>, u32)>> = std::sync::Mutex::new(Vec::new());
/// The rules of the process let it use this service, so it is found now.
pub fn keep(name: &CStr) {
    let mut port = 0;
    if unsafe { bootstrap_look_up(BOOTSTRAP, name.as_ptr(), &mut port) } == SUCCESS {
        KEPT.lock().unwrap().push((name.to_bytes().to_vec(), port));
    }
}
pub unsafe extern "C" fn bootstrap_look_up(_port: u32, name: *const c_char, out: *mut u32) -> c_int {
    let name = CStr::from_ptr(name).to_bytes();
    {
        let mut s = space();
        let kept = || KEPT.lock().unwrap().iter().find(|k| k.0 == name).map(|k| k.1);
        if let Some(p) = s.services.get(name).copied().or_else(kept).filter(|p| s.ports.contains_key(p)) {
            s.acquire(p, MAKE_SEND);
            *out = p;
            return SUCCESS;
        }
    }
    let Some(fd) = socket(true) else {
        crate::debug!("no way to look for the service {}", String::from_utf8_lossy(name));
        return NOT_PRIVILEGED;
    };
    let (a, size) = address(name);
    if libc::connect(fd.as_raw_fd(), (&raw const a).cast(), size) != 0 || !same_user(&fd) {
        return UNKNOWN_SERVICE;
    }
    let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    libc::poll(&mut p, 1, 5000);
    let wire::Read::Packet(bytes, fds) = wire::read(&fd) else { return UNKNOWN_SERVICE };
    match space().decode(0, &bytes, fds) {
        Some(m) => {
            *out = super::super::get(m.bytes.as_ptr(), 12);
            SUCCESS
        }
        None => UNKNOWN_SERVICE,
    }
}
pub extern "C" fn bootstrap_strerror(code: c_int) -> *const c_char {
    match code {
        0 => c"success",
        NOT_PRIVILEGED => c"operation not permitted",
        UNKNOWN_SERVICE => c"unknown service name",
        SERVICE_ACTIVE => c"service active",
        _ => c"unknown error",
    }
    .as_ptr()
}
