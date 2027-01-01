//! TLS support for Surf using libtls (pure Rust).
//!
//! Replaces the former BearSSL C wrapper with the native Rust TLS library.

use anyos_std::net;

pub type TlsHandle = u32;

/// Initialize libtls transport callbacks. Called lazily on first use.
fn ensure_initialized() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static INITIALIZED: AtomicBool = AtomicBool::new(false);
    if !INITIALIZED.swap(true, Ordering::SeqCst) {
        libtls::set_transport(tcp_send, tcp_recv, sleep, random);
    }
}

fn tcp_send(fd: u32, data: &[u8]) -> i32 {
    let n = net::tcp_send(fd, data);
    if n == u32::MAX {
        -1
    } else {
        n as i32
    }
}

/// How long a response header or download may stay silent before it counts as broken.
pub(crate) const PATIENCE_MS: u32 = 60_000;
static PATIENT: [core::sync::atomic::AtomicU32; 32] = [const { core::sync::atomic::AtomicU32::new(0) }; 32];

/// Extend the body timeout for downloads.
pub(crate) fn be_patient(sock: u32, on: bool) {
    use core::sync::atomic::Ordering::SeqCst;
    let (old, new) = if on { (0, sock.wrapping_add(1)) } else { (sock.wrapping_add(1), 0) };
    let _ = PATIENT.iter().any(|slot| slot.compare_exchange(old, new, SeqCst, SeqCst).is_ok());
}

// The TLS transport callback only receives a socket number. Share the
// deadline for this read, without holding the registry lock across I/O.
use crate::http::headers::Wait;
use alloc::vec::Vec;
use libstd::sync::Mutex;
static HEADERS: Mutex<Vec<(u32, Wait)>> = Mutex::new(Vec::new());

pub(crate) fn recv_header(sock: u32, handle: TlsHandle, buf: &mut [u8], wait: Wait) -> i32 {
    let Ok(mut entries) = HEADERS.lock() else { return -1 };
    entries.push((sock, wait));
    drop(entries);
    let count = recv(handle, buf);
    if let Ok(mut entries) = HEADERS.lock() {
        entries.retain(|(fd, _)| *fd != sock);
    }
    count
}

fn tcp_recv(fd: u32, buf: &mut [u8]) -> i32 {
    let sock = fd;
    let header = HEADERS.lock().ok().and_then(|entries| {
        entries.iter().find(|(socket, _)| *socket == fd).map(|(_, wait)| *wait)
    });
    let patient = PATIENT.iter().any(|slot| slot.load(core::sync::atomic::Ordering::Relaxed) == fd.wrapping_add(1));
    let limit = if patient { PATIENCE_MS } else { 5_000 };
    let start = anyos_std::sys::uptime_ms();
    loop {
        let remaining = if let Some(wait) = header {
            let Ok(ms) = wait.remaining() else { return -1 };
            ms.min(50)
        } else {
            let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(start);
            if elapsed >= limit { return -1; }
            limit - elapsed
        };
        let avail = net::tcp_recv_available(sock);
        match avail {
            u32::MAX => return -1,
            0xFFFF_FFFE => return 0,
            n if n > 0 => {
                let read_len = (n as usize).min(buf.len());
                let n = net::tcp_recv(sock, &mut buf[..read_len]);
                if n == 0 {
                    return 0;
                }
                if n != u32::MAX {
                    return n as i32;
                }
            }
            _ => {}
        }
        // Recheck the socket after wakeup, including FIN and reset. Keep the
        // old backoff for a failed read or a kernel without the wait operation.
        #[cfg(target_arch = "x86_64")]
        if avail == 0 && net::tcp_wait_readable(&[sock], remaining.min(1000)) {
            continue;
        }
        anyos_std::process::sleep(remaining.min(10));
    }
}

fn sleep(ms: u32) {
    anyos_std::process::sleep(ms);
}

fn random(buf: &mut [u8]) -> u32 {
    anyos_std::sys::random(buf) as u32
}

/// Establish a TLS connection over an existing TCP socket.
pub fn connect(fd: u32, host: &str) -> i32 {
    ensure_initialized();
    libtls::connect(fd, host)
}

/// Whether `connect` failed because of the certificate, not the connection.
pub fn refused(code: i32) -> bool {
    matches!(code, -9 | -10 | -21) || libtls::may_be_trusted(code)
}

/// Send data over the TLS connection.
pub fn send(handle: TlsHandle, data: &[u8]) -> i32 {
    libtls::send(handle, data)
}

/// Receive data from the TLS connection.
pub fn recv(handle: TlsHandle, buf: &mut [u8]) -> i32 {
    libtls::recv(handle, buf)
}

/// Receive at most one record, `None` if it carried no data.
pub fn recv_record(handle: TlsHandle, buf: &mut [u8]) -> Option<i32> {
    match libtls::recv_record(handle, buf) {
        libtls::NO_DATA => None,
        n => Some(n),
    }
}

/// Close the TLS connection.
pub fn close(handle: TlsHandle) {
    libtls::close(handle);
}

/// Get the last error code.
pub fn last_error(handle: TlsHandle) -> i32 {
    libtls::last_error(handle)
}
