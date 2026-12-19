//! One connection per process. Only the worker touches BearSSL or the socket.
//! No calls into anyUI or blocking I/O inside a mailbox operation.
use crate::wire::{self, Link, Result};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use anyos_std::{net, process, sys};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering::*},
};

extern "C" {
    fn client_start(socket: *const c_void, seed: *const u8) -> i32;
    fn client_read(p: *mut u8, n: usize) -> i32;
    fn client_write(p: *const u8, n: usize) -> i32;
    fn client_leaf(out: *mut *const u8) -> usize;
    fn client_pending() -> i32;
    fn client_clear();
}

pub struct Job {
    pub bounds: (u32, u32),
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
}
impl Drop for Job {
    fn drop(&mut self) {
        // Zeroing the entire UTF-8 string preserves its validity.
        unsafe {
            wire::wipe(self.password.as_bytes_mut());
        }
    }
}
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
}
#[derive(Default)]
pub struct Mailbox {
    pub job: Option<Job>,
    pub certificate: Option<[u8; 32]>,
    pub approved: bool,
    pub latest: Option<Frame>,
    pub input: Vec<[u16; 4]>,
    pub error: Option<&'static str>,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static MAIL: AtomicPtr<Mailbox> = AtomicPtr::new(ptr::null_mut());
pub static STOP: AtomicBool = AtomicBool::new(false);

pub fn shared<T>(action: impl FnOnce(&mut Mailbox) -> T) -> T {
    while BUSY.swap(true, Acquire) {
        process::yield_cpu();
    }
    let mut p = MAIL.load(Relaxed);
    if p.is_null() {
        p = Box::into_raw(Box::new(Mailbox::default()));
        MAIL.store(p, Relaxed);
    }
    // The mailbox lives for the process lifetime, BUSY serializes both threads.
    let result = action(unsafe { &mut *p });
    BUSY.store(false, Release);
    result
}

struct Socket {
    fd: u32,
    start: core::cell::Cell<u32>,
}
struct Transport<'a> {
    socket: &'a Socket,
    host: &'a str,
    bounds: (u32, u32),
    tls: bool,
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
        !STOP.load(Acquire) && sys::uptime_ms().wrapping_sub(self.start.get()) < 12000
    }
    fn recv(&self, p: &mut [u8]) -> i32 {
        while self.alive() {
            match net::tcp_recv_available(self.fd) {
                0 => process::sleep(1),
                n if n >= u32::MAX - 1 => break,
                n => {
                    let len = p.len().min(n as usize);
                    let got = net::tcp_recv(self.fd, &mut p[..len]) as usize;
                    if got > 0 && got <= len {
                        return got as i32;
                    }
                    break;
                }
            }
        }
        -1
    }
    fn write(&self, p: &[u8]) -> i32 {
        if self.alive() {
            let sent = net::tcp_send(self.fd, p) as usize;
            if sent > 0 && sent <= p.len() {
                return sent as i32;
            }
        }
        -1
    }
}
#[no_mangle]
unsafe extern "C" fn client_recv(s: *const Socket, p: *mut u8, n: usize) -> i32 {
    (*s).recv(core::slice::from_raw_parts_mut(p, n))
}
#[no_mangle]
unsafe extern "C" fn client_send(s: *const Socket, p: *const u8, n: usize) -> i32 {
    (*s).write(core::slice::from_raw_parts(p, n))
}
// Called synchronously by the TLS worker only after proving key possession.
// Polling is bounded and does not hold the mailbox while waiting for the UI.
#[no_mangle]
unsafe extern "C" fn client_trust(s: *const Socket, pin: *const [u8; 32]) -> i32 {
    shared(|m| m.certificate = Some(*pin));
    let now = sys::uptime_ms();
    while !STOP.load(Acquire) && sys::uptime_ms().wrapping_sub(now) < 90000 {
        if shared(|m| m.approved) {
            (*s).start.set(sys::uptime_ms());
            return 1;
        }
        process::sleep(20);
    }
    0
}
const CLOSED: &str = "Verbindung beendet oder Zeitlimit erreicht";
impl Link for Transport<'_> {
    fn preferences(&self) -> (u16, u16, u16) {
        let layout = match anyos_std::kbd::get_layout() {
            1 => 0x407,
            2 => 0x807,
            3 => 0x40c,
            4 => 0x415,
            _ => 0x409,
        };
        (
            self.bounds.0.max(640) as u16,
            self.bounds.1.max(480) as u16,
            layout,
        )
    }
    fn nla(&mut self, user: &str, password: &str) -> Result<()> {
        let mut der = ptr::null();
        let len = unsafe { client_leaf(&mut der) };
        if !self.tls || len == 0 || der.is_null() {
            return Err(CLOSED);
        }
        let cert = unsafe { core::slice::from_raw_parts(der, len) }.to_vec();
        let mut nonce = zeroize::Zeroizing::new([0u8; 56]);
        if !sys::random_strong(&mut nonce[..]) {
            return Err("Zufallsquelle nicht verfügbar");
        }
        crate::credssp::authenticate(self, &cert, self.host, user, password, &nonce)
    }
    fn secure(&mut self) -> Result<()> {
        let mut seed = [0; 48];
        self.tls = sys::random_strong(&mut seed)
            && unsafe { client_start((self.socket as *const Socket).cast(), seed.as_ptr()) == 1 };
        wire::wipe(&mut seed);
        self.tls
            .then_some(())
            .ok_or("TLS-Verbindung fehlgeschlagen oder Zeit abgelaufen")
    }
    fn send(&mut self, mut p: &[u8]) -> Result<()> {
        if self.tls {
            return (unsafe { client_write(p.as_ptr(), p.len()) } == 1)
                .then_some(())
                .ok_or(CLOSED);
        }
        while !p.is_empty() {
            let n = self.socket.write(p);
            if n <= 0 {
                return Err(CLOSED);
            }
            p = &p[n as usize..];
        }
        Ok(())
    }
    fn read(&mut self, mut p: &mut [u8]) -> Result<()> {
        if self.tls {
            return (unsafe { client_read(p.as_mut_ptr(), p.len()) } == 1)
                .then_some(())
                .ok_or(CLOSED);
        }
        while !p.is_empty() {
            let n = self.socket.recv(p);
            if n <= 0 {
                return Err(CLOSED);
            }
            p = &mut p[n as usize..];
        }
        Ok(())
    }
}

fn run(job: Job) -> Result<()> {
    let mut ip = [0; 4];
    if let Ok(addr) = job.host.parse::<core::net::Ipv4Addr>() {
        ip = addr.octets();
    } else if net::dns(&job.host, &mut ip) != 0 {
        return Err("Rechnername nicht gefunden");
    }
    let fd = net::tcp_connect(&ip, job.port, 6000);
    if fd == u32::MAX {
        return Err("Rechner nicht erreichbar");
    }
    let connection = Socket {
        fd,
        start: core::cell::Cell::new(sys::uptime_ms()),
    };
    let target = job.host.clone();
    let mut socket = Transport {
        socket: &connection,
        host: &target,
        bounds: job.bounds,
        tls: false,
    };
    let (channels, w, h) = wire::connect(&mut socket, &job.user, &job.password)?;
    drop(job);
    let (w, h) = (w as usize, h as usize);
    let mut pixels = vec![0xff000000; w * h];
    let mut dirty = false;
    let mut last = sys::uptime_ms();
    let mut events = Vec::new();
    while !STOP.load(Acquire) {
        let now = sys::uptime_ms();
        connection.start.set(now);
        shared(|m| core::mem::swap(&mut events, &mut m.input));
        for event in events.drain(..) {
            wire::input(&channels, &mut socket, event)?;
        }
        let ready = unsafe { client_pending() != 0 } || net::tcp_recv_available(fd) != 0;
        if ready {
            wire::update(&channels, &mut socket, w, &mut pixels)?;
            dirty = true;
        }
        if dirty && (!ready || now.wrapping_sub(last) >= 32) && shared(|m| m.latest.is_none()) {
            let frame = Frame {
                w,
                h,
                pixels: pixels.clone(),
            };
            shared(|m| m.latest = Some(frame));
            dirty = false;
            last = now;
        }
        if !ready {
            process::sleep(4);
        }
    }
    Ok(())
}
pub fn worker() {
    if let Some(job) = shared(|m| m.job.take()) {
        let result = run(job);
        if !STOP.load(Acquire) {
            shared(|m| m.error = result.err());
        }
    }
}
