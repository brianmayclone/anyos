//! Strict deadlines for whole protocol messages, including the TLS handshake.
//! A connection runs in its own process. C only borrows a stable Socket
//! reference until Transport::drop scrubs the engine and inherited key.
use super::protocol::Link;
use anyos_std::{net, process, sys};
use core::cell::Cell;

extern "C" {
    fn rdp_identity(seed: *const u8, fingerprint: *mut u8) -> i32;
    fn rdp_tls_start(socket: *const core::ffi::c_void, seed: *const u8) -> i32;
    fn rdp_tls_accelerated() -> i32;
    fn rdp_tls_pending() -> i32;
    fn rdp_tls_read(dst: *mut u8, n: usize) -> i32;
    fn rdp_tls_write(src: *const u8, n: usize) -> i32;
    fn rdp_tls_clear();
}

fn seeded(action: impl FnOnce(*const u8) -> i32) -> bool {
    let mut seed = [0; 48];
    let ok = sys::random_strong(&mut seed) && action(seed.as_ptr()) == 1;
    for byte in &mut seed {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    ok
}

pub fn new_identity() -> Option<[u8; 32]> {
    let mut fingerprint = [0; 32];
    seeded(|seed| unsafe { rdp_identity(seed, fingerprint.as_mut_ptr()) }).then_some(fingerprint)
}

pub fn clear() {
    unsafe { rdp_tls_clear() }
}

pub struct Socket {
    id: u32,
    token: u32,
    start: Cell<u32>,
    limit: Cell<u32>,
}

impl Socket {
    pub fn new(id: u32, token: u32) -> Self {
        Self {
            id,
            token,
            start: Cell::new(sys::uptime_ms()),
            limit: Cell::new(12_000),
        }
    }

    pub fn timeout(&self, ms: u32) {
        self.start.set(sys::uptime_ms());
        self.limit.set(ms);
    }

    fn live(&self) -> bool {
        sys::uptime_ms().wrapping_sub(self.start.get()) < self.limit.get()
            && process::desktop_session() == Some(self.token)
    }

    fn recv(&self, bytes: &mut [u8]) -> i32 {
        while self.live() {
            match net::tcp_recv_available(self.id) {
                0 => process::sleep(1),
                n if n >= u32::MAX - 1 => break,
                n => {
                    let len = bytes.len().min(n as usize);
                    let got = net::tcp_recv(self.id, &mut bytes[..len]);
                    if got > 0 && got as usize <= len {
                        return got as i32;
                    }
                    break;
                }
            }
        }
        -1
    }

    fn send(&self, bytes: &[u8]) -> i32 {
        if self.live() {
            let n = net::tcp_send(self.id, bytes);
            if n > 0 && n as usize <= bytes.len() {
                return n as i32;
            }
        }
        -1
    }

    pub fn accelerated(&self) -> bool {
        unsafe { rdp_tls_accelerated() != 0 }
    }

    pub fn readable(&self) -> bool {
        unsafe { rdp_tls_pending() != 0 || net::tcp_recv_available(self.id) != 0 }
    }
}

#[no_mangle]
unsafe extern "C" fn rdp_recv(socket: *const Socket, dst: *mut u8, len: usize) -> i32 {
    (*socket).recv(core::slice::from_raw_parts_mut(dst, len))
}

#[no_mangle]
unsafe extern "C" fn rdp_send(socket: *const Socket, src: *const u8, len: usize) -> i32 {
    (*socket).send(core::slice::from_raw_parts(src, len))
}

pub struct Transport<'a> {
    socket: &'a Socket,
    tls: bool,
}

impl<'a> Transport<'a> {
    pub fn new(socket: &'a Socket) -> Self {
        Self { socket, tls: false }
    }
}

impl Drop for Transport<'_> {
    fn drop(&mut self) {
        clear();
    }
}

impl Link for Transport<'_> {
    fn start_tls(&mut self) -> bool {
        if self.tls {
            return false;
        }
        self.tls =
            seeded(|seed| unsafe { rdp_tls_start((self.socket as *const Socket).cast(), seed) });
        self.tls
    }

    fn read_exact(&mut self, mut data: &mut [u8]) -> bool {
        if self.tls {
            return self.socket.live()
                && unsafe { rdp_tls_read(data.as_mut_ptr(), data.len()) == 1 };
        }
        while !data.is_empty() {
            let n = self.socket.recv(data);
            if n <= 0 {
                return false;
            }
            data = &mut data[n as usize..];
        }
        true
    }

    fn write_all(&mut self, mut data: &[u8]) -> bool {
        if self.tls {
            return self.socket.live() && unsafe { rdp_tls_write(data.as_ptr(), data.len()) == 1 };
        }
        while !data.is_empty() {
            let n = self.socket.send(data);
            if n <= 0 {
                return false;
            }
            data = &data[n as usize..];
        }
        true
    }
}
