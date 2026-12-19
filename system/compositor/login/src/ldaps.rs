//! Single LDAPS bind at a time. Network operations stay off the UI thread.
use crate::directory::{self, Profile, Transport};
use alloc::{boxed::Box, string::String, vec::Vec};
use anyos_std::{net, process, sys};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering::*},
};

extern "C" {
    fn client_start(socket: *const c_void, seed: *const u8) -> i32;
    fn client_read(buf: *mut u8, len: usize) -> i32;
    fn client_write(buf: *const u8, len: usize) -> i32;
    fn client_clear();
}
struct Socket {
    fd: u32,
    start: u32,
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
        sys::uptime_ms().wrapping_sub(self.start) < 10000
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
fn authenticate(p: &Profile, pass: &[u8]) -> Option<()> {
    let mut ip = [0; 4];
    let mut seed = [0; 48];
    if let Ok(addr) = p.host.parse::<core::net::Ipv4Addr>() {
        ip = addr.octets();
    } else if net::dns(p.host, &mut ip) != 0 {
        return None;
    }
    if !sys::random_strong(&mut seed) {
        return None;
    }
    let fd = net::tcp_connect(&ip, 636, 5000);
    if fd == u32::MAX {
        return None;
    }
    let mut socket = Socket {
        fd,
        start: sys::uptime_ms(),
        pin: p.pin,
    };
    let success = unsafe { client_start((&socket as *const Socket).cast(), seed.as_ptr()) };
    directory::wipe(&mut seed);
    if success != 1 {
        return None;
    }
    directory::verify(&mut socket, p, pass)
}

struct Job {
    uid: u16,
    name: String,
    pass: Vec<u8>,
}
impl Drop for Job {
    fn drop(&mut self) {
        directory::wipe(&mut self.pass)
    }
}
static NEXT: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
static SUCCESS: AtomicBool = AtomicBool::new(false);
fn worker() {
    let ptr = NEXT.swap(ptr::null_mut(), AcqRel);
    if ptr.is_null() {
        return;
    }
    let job = unsafe { Box::from_raw(ptr) };
    let mut config = [0; 4096];
    let Some(line) = process::directory_profile(job.uid, &mut config) else {
        return;
    };
    let Some(p) = Profile::parse(line, &job.name) else {
        return;
    };
    if authenticate(&p, &job.pass).is_some() {
        let mut current = [0; 4096];
        if process::directory_profile(job.uid, &mut current) == Some(line) {
            SUCCESS.store(true, Release);
        }
    }
}
pub struct Pending {
    thread: process::Thread,
    uid: u16,
}
impl Pending {
    pub fn begin(uid: u16, name: &str, password: &[u8]) -> Option<Self> {
        SUCCESS.store(false, Release);
        let job = Box::new(Job {
            uid,
            name: String::from(name),
            pass: password.to_vec(),
        });
        NEXT.store(Box::into_raw(job), Release);
        match process::Thread::spawn_with_stack(worker, 256 * 1024, "LDAPS") {
            Ok(thread) => Some(Self { thread, uid }),
            Err(_) => {
                unsafe { drop(Box::from_raw(NEXT.swap(ptr::null_mut(), AcqRel))) };
                None
            }
        }
    }
    pub fn poll(&mut self) -> Option<bool> {
        self.thread.try_join()?;
        Some(
            SUCCESS.swap(false, AcqRel)
                && process::set_identity(self.uid) == 0
                && process::getuid() == self.uid,
        )
    }
}
