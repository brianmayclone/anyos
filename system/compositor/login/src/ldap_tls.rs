//! One pinned LDAP TLS connection per process.
use super::Transport;
use alloc::boxed::Box;
use anyos_std::{net, process, sys};
use core::ffi::c_void;
extern "C" {
    fn client_start(socket: *const c_void, seed: *const u8) -> i32;
    fn client_read(buf: *mut u8, len: usize) -> i32;
    fn client_write(buf: *const u8, len: usize) -> i32;
    fn client_clear();
}
pub struct Socket {
    fd: u32,
    start: u32,
    budget: u32,
    pin: [u8; 32],
}
impl Drop for Socket {
    fn drop(&mut self) {
        unsafe {
            client_clear();
        }
        net::tcp_close(self.fd);
    }
}
impl Socket {
    fn alive(&self) -> bool {
        sys::uptime_ms().wrapping_sub(self.start) < self.budget
    }
}
impl Transport for Socket {
    fn read(&mut self, out: &mut [u8]) -> Option<()> {
        (unsafe { client_read(out.as_mut_ptr(), out.len()) } == 1).then_some(())
    }
    fn send(&mut self, data: &[u8]) -> Option<()> {
        (unsafe { client_write(data.as_ptr(), data.len()) } == 1).then_some(())
    }
}
#[no_mangle]
unsafe extern "C" fn client_recv(s: *const Socket, p: *mut u8, n: usize) -> i32 {
    let s = &*s;
    while s.alive() {
        match net::tcp_recv_available(s.fd) {
            0 => process::sleep(2),
            v if v >= u32::MAX - 1 => break,
            v => {
                let len = n.min(v as usize);
                let got = net::tcp_recv(s.fd, core::slice::from_raw_parts_mut(p, len)) as usize;
                if got > 0 && got <= len {
                    return got as i32;
                }
                break;
            }
        }
    }
    -1
}
#[no_mangle]
unsafe extern "C" fn client_send(s: *const Socket, p: *const u8, n: usize) -> i32 {
    let s = &*s;
    if s.alive() {
        let sent = net::tcp_send(s.fd, core::slice::from_raw_parts(p, n)) as usize;
        if sent > 0 && sent <= n {
            return sent as i32;
        }
    }
    -1
}
#[no_mangle]
unsafe extern "C" fn client_trust(s: *const Socket, pin: *const [u8; 32]) -> i32 {
    ((*s).pin == *pin) as i32
}

// BearSSL retains the callback pointer while the connection is in use.
// A fixed heap address lets callers move the handle between stack frames.
pub(super) fn open(host: &str, pin: [u8; 32], budget: u32) -> Option<(Box<Socket>, [u8; 48])> {
    let mut ip = [0; 4];
    let mut seed = [0; 48];
    if let Ok(addr) = host.parse::<core::net::Ipv4Addr>() {
        ip = addr.octets();
    } else if net::dns(host, &mut ip) != 0 {
        return None;
    }
    if !sys::random_strong(&mut seed) {
        return None;
    }
    let fd = net::tcp_connect(&ip, 636, 5000);
    if fd == u32::MAX {
        return None;
    }
    let socket = Box::new(Socket {
        fd,
        start: sys::uptime_ms(),
        budget,
        pin,
    });
    Some((socket, seed))
}
pub fn connect(host: &str, pin: [u8; 32], budget: u32) -> Option<Box<Socket>> {
    let (socket, mut seed) = open(host, pin, budget)?;
    let success = unsafe { client_start((&*socket as *const Socket).cast(), seed.as_ptr()) };
    for byte in &mut seed {
        unsafe { core::ptr::write_volatile(byte, 0) }
    }
    if success != 1 {
        return None;
    }
    Some(socket)
}
