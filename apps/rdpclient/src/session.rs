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
    pub kerberos: bool,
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
impl Drop for Transport<'_> {
    fn drop(&mut self) {
        unsafe {
            client_clear();
        }
    }
}
impl Drop for Socket {
    fn drop(&mut self) {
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
        if user.contains('@') {
            let host = self.host;
            return crate::credssp::kerberos::authenticate(
                self,
                &mut Kdc::default(),
                &cert,
                host,
                user,
                password,
            );
        }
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

// A separate TCP socket for the KDC must never clear the live RDP TLS context.
#[derive(Default)]
struct Kdc {
    realm: String,
    targets: Vec<(String, u16)>,
    cached: Option<[u8; 4]>,
}
impl crate::credssp::kerberos::Realm for Kdc {
    fn random(&mut self, out: &mut [u8]) -> Result<()> {
        sys::random_strong(out)
            .then_some(())
            .ok_or("Zufallsquelle nicht verfügbar")
    }
    fn utc(&self) -> Result<String> {
        let mut b = [0; 8];
        let rc = sys::time(&mut b);
        let y = u16::from_le_bytes([b[0], b[1]]);
        if rc != 0 || y < 2020 {
            return Err("Systemuhr für Kerberos prüfen.");
        }
        Ok(alloc::format!(
            "{y:04}{:02}{:02}{:02}{:02}{:02}Z",
            b[2],
            b[3],
            b[4],
            b[5],
            b[6]
        ))
    }
    fn exchange(&mut self, domain: &str, msg: &[u8]) -> Result<Vec<u8>> {
        if self.realm != domain {
            self.targets = discover(domain)?;
            self.realm = String::from(domain);
            self.cached = None;
        }
        while let Some((host, port)) = self.targets.first() {
            if STOP.load(Acquire) {
                return Err(CLOSED);
            }
            let mut ip = [0; 4];
            if let Some(addr) = self.cached {
                ip = addr
            }
            if self.cached.is_some() || net::dns(host, &mut ip) == 0 {
                if let Ok(reply) = framed_exchange(&ip, *port, msg, false) {
                    self.cached = Some(ip);
                    return Ok(reply);
                }
            }
            self.targets.remove(0);
            self.cached = None;
        }
        Err("Kerberos nicht erreichbar. DNS und KDC prüfen.")
    }
}

fn discover(domain: &str) -> Result<Vec<(String, u16)>> {
    use crate::credssp::kerberos::srv;
    let domain = domain.to_ascii_lowercase();
    let mut config = [0; 24];
    let mut seed = [0; 4];
    if !sys::random_strong(&mut seed) {
        return Err("Zufallsquelle nicht verfügbar");
    }
    let id = u16::from_be_bytes([seed[0], seed[1]]);
    let query = srv::query(&domain, id)?;
    let server: [u8; 4] = if net::get_config(&mut config) == 0 {
        config[12..16].try_into().unwrap()
    } else {
        [0; 4]
    };
    if server != [0; 4] {
        let local = 49152 + (u16::from_be_bytes([seed[2], seed[3]]) % 16384);
        let mut reply = None;
        if net::udp_bind(local) == 0 {
            net::udp_set_opt(local, 2, 900);
            let mut buf = [0; 4104];
            if net::udp_sendto(&server, 53, local, &query, 0) != u32::MAX {
                let n = net::udp_recvfrom(local, &mut buf) as usize;
                if (20..=buf.len()).contains(&n)
                    && buf[..4] == server
                    && buf[4..6] == 53u16.to_le_bytes()
                    && buf[8..10] == id.to_be_bytes()
                    && buf[10] & 2 == 0
                {
                    reply = Some(buf[8..n].to_vec());
                }
            }
            net::udp_unbind(local);
        }
        if let Some(packet) = reply.or_else(|| framed_exchange(&server, 53, &query, true).ok()) {
            let records = srv::parse(&packet, &domain, id, || {
                if !sys::random_strong(&mut seed) {
                    return Err("Zufallsquelle nicht verfügbar");
                }
                Ok(u32::from_be_bytes(seed))
            })?;
            if !records.is_empty() {
                return Ok(records.into_iter().map(|t| (t.name, t.port)).collect());
            }
        }
    }
    // Preserve installations using static hosts or a realm A record.
    Ok(vec![(domain, 88)])
}

// DNS over TCP uses a two-byte length, Kerberos uses four.
fn framed_exchange(ip: &[u8; 4], port: u16, msg: &[u8], dns: bool) -> Result<Vec<u8>> {
    const ERR: &str = "Namens- oder Kerberos-Dienst nicht erreichbar";
    let offset = if dns { 2 } else { 0 };
    let fd = net::tcp_connect(ip, port, if dns { 900 } else { 2300 });
    if fd == u32::MAX {
        return Err(ERR);
    }
    let socket = Socket {
        fd,
        start: core::cell::Cell::new(sys::uptime_ms()),
    };
    for mut chunk in [&(msg.len() as u32).to_be_bytes()[offset..], msg] {
        while !chunk.is_empty() {
            let n = socket.write(chunk);
            if n <= 0 {
                return Err(ERR);
            }
            chunk = &chunk[n as usize..];
        }
    }
    let read = |mut p: &mut [u8]| -> Result<()> {
        while !p.is_empty() {
            let n = socket.recv(p);
            if n <= 0 {
                return Err(ERR);
            }
            p = &mut p[n as usize..];
        }
        Ok(())
    };
    let mut header = [0; 4];
    read(&mut header[offset..])?;
    let n = u32::from_be_bytes(header) as usize;
    if !(1..=65535).contains(&n) {
        return Err("Ungültige Kerberos-Nachrichtenlänge");
    }
    let mut response = vec![0; n];
    read(&mut response)?;
    Ok(response)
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
    let kerberos = job.user.contains('@');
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
                kerberos,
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
