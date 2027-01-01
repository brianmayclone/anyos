//! Single-connection transport for native HTTP clients. The TLS path
//! accepts the servers that libtls accepts, see docs/certificates.md.
//! Response framing and any redirect policy belong to the caller.
#![no_std]
extern crate alloc;
#[cfg(feature = "host")]
extern crate std;
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use zeroize::Zeroizing;
pub type Result<T> = core::result::Result<T, &'static str>;

/// Budgets in milliseconds. DNS is a blocking native operation, so a
/// resolver overrun can only be reported when the lookup returns. `send` and
/// `receive` count since the last data in that direction, so a long transfer
/// that makes progress does not end. `total` is the end of the whole exchange.
#[derive(Clone, Copy)]
pub struct Timeouts {
    pub resolve: u32,
    pub connect: u32,
    pub send: u32,
    pub receive: u32,
    pub total: u32,
}

/// Native resolution failed before a TCP connection was attempted.
pub const DNS_FAILED: &str = "DNS lookup failed";

/// What the reader of a response returns when a time limit ended the wait.
pub const TIMED_OUT: i32 = -2;

type Handle = *mut u64;
extern "C" {
    fn https_tls_size() -> usize;
    fn https_tls_init(
        state: Handle,
        name: *const u8,
        entropy: *const u8,
        ctx: *mut Socket,
        rd: extern "C" fn(*mut Socket, *mut u8, usize) -> i32,
        wr: extern "C" fn(*mut Socket, *const u8, usize) -> i32,
    ) -> i32;
    fn https_tls_refused(state: Handle) -> i32;
    fn https_tls_lost(state: Handle) -> i32;
    fn https_tls_send(state: Handle, buf: *const u8, len: usize) -> i32;
    fn https_tls_read(state: Handle, buf: *mut u8, len: usize) -> i32;
}

#[cfg(not(feature = "host"))]
mod native {
    use crate::Result;
    use anyos_std::{net, process, sys};
    pub struct Socket {
        fd: u32,
        start: u32,
        /// when data last went out or came in
        last: u32,
        limits: super::Timeouts,
        wanted: fn() -> bool,
        pub(super) interruptible: bool,
        pub late: bool,
    }
    impl Socket {
        /// The limits of the next request on the same connection.
        pub fn renew(&mut self, limits: super::Timeouts) {
            let now = sys::uptime_ms();
            (self.start, self.last, self.limits, self.late) = (now, now, limits, false);
        }
        pub(super) fn extend_total(&mut self, ms: u32) {
            self.limits.total = self.limits.total.saturating_add(ms);
        }
        /// Open, and the server sent nothing that nobody asked for.
        pub fn quiet(&mut self) -> bool {
            net::tcp_recv_available(self.fd) == 0
        }
        fn in_time(&self, idle: u32) -> bool {
            let now = sys::uptime_ms();
            now.wrapping_sub(self.last) < idle && now.wrapping_sub(self.start) < self.limits.total
        }
    }
    impl Drop for Socket {
        fn drop(&mut self) {
            net::tcp_close(self.fd);
        }
    }
    impl Socket {
        pub fn connect(host: &str, port: u16, timeouts: super::Timeouts, wanted: fn() -> bool) -> Result<Self> {
            let start = sys::uptime_ms();
            let mut ip = [127, 0, 0, 1];
            if let Ok(addr) = host.parse::<core::net::Ipv4Addr>() {
                ip = addr.octets();
            } else if net::dns(host, &mut ip) != 0 {
                return Err(super::DNS_FAILED);
            }
            if sys::uptime_ms().wrapping_sub(start) >= timeouts.resolve {
                return Err("Timeout");
            }
            let fd = net::tcp_connect(&ip, port, timeouts.connect);
            if fd == u32::MAX {
                return Err("Cannot connect to server");
            }
            let now = sys::uptime_ms();
            Ok(Self { fd, start: now, last: now, limits: timeouts, wanted, interruptible: false, late: false })
        }
        pub fn write(&mut self, data: &[u8]) -> i32 {
            if !self.in_time(self.limits.send) {
                return -1;
            }
            let n = net::tcp_send(self.fd, &data[..data.len().min(8192)]) as i32;
            if n > 0 {
                self.last = sys::uptime_ms();
            }
            n
        }
        pub fn read(&mut self, out: &mut [u8]) -> i32 {
            // The time the caller needed for the data before does not count.
            self.last = sys::uptime_ms();
            while self.in_time(self.limits.receive) {
                if !(self.wanted)() {
                    return -1;
                }
                // A native recv on an empty socket can sleep for three seconds.
                // This connection owns the only reader, so buffered bytes are
                // still available when we enter recv.
                if self.interruptible {
                    match net::tcp_recv_available(self.fd) {
                        u32::MAX => return -1,
                        0xffff_fffe => return 0,
                        0 => {
                            let now = sys::uptime_ms();
                            let idle = self.limits.receive.saturating_sub(now.wrapping_sub(self.last));
                            let total = self.limits.total.saturating_sub(now.wrapping_sub(self.start));
                            let wait = idle.min(total).min(100);
                            if wait == 0 {
                                break;
                            }
                            #[cfg(target_pointer_width = "64")]
                            if net::tcp_wait_readable(&[self.fd], wait) {
                                continue;
                            }
                            process::sleep(wait.min(20));
                            continue;
                        }
                        _ => {}
                    }
                }
                let n = net::tcp_recv(self.fd, out);
                if n != u32::MAX {
                    return n as i32;
                }
                match net::tcp_recv_available(self.fd) {
                    u32::MAX => break,
                    0xffff_fffe => return 0,
                    0 => process::sleep(20),
                    _ => {}
                }
            }
            self.late = !self.in_time(self.limits.receive);
            -1
        }
    }
    pub fn entropy(out: &mut [u8; 32]) -> Result<()> {
        (sys::random(out) == 32).then_some(()).ok_or("TLS needs entropy")
    }
}
#[cfg(feature = "host")]
mod native {
    use crate::Result;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    };
    pub struct Socket {
        stream: TcpStream,
        pub late: bool,
    }
    impl Socket {
        pub fn renew(&mut self, _limits: super::Timeouts) {
            self.late = false;
        }
        pub fn quiet(&mut self) -> bool {
            let _ = self.stream.set_nonblocking(true);
            let quiet = matches!(self.stream.peek(&mut [0]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
            quiet && self.stream.set_nonblocking(false).is_ok()
        }
        pub fn connect(host: &str, port: u16, timeouts: super::Timeouts, _wanted: fn() -> bool) -> Result<Self> {
            let stream = TcpStream::connect((host, port)).map_err(|_| "connect")?;
            stream
                .set_read_timeout(Some(Duration::from_millis(timeouts.receive as u64)))
                .map_err(|_| "timeout")?;
            stream
                .set_write_timeout(Some(Duration::from_millis(timeouts.send as u64)))
                .map_err(|_| "timeout")?;
            Ok(Self { stream, late: false })
        }
        pub fn read(&mut self, data: &mut [u8]) -> i32 {
            match self.stream.read(data) {
                Ok(n) => n as i32,
                Err(e) => {
                    self.late = matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut);
                    -1
                }
            }
        }
        pub fn write(&mut self, data: &[u8]) -> i32 {
            self.stream.write(data).map(|n| n as i32).unwrap_or(-1)
        }
    }
    pub fn entropy(out: &mut [u8; 32]) -> Result<()> {
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(out)).map_err(|_| "rng")
    }
}
use native::Socket;

/// The certificates of a server as https.c collects them, each behind its
/// length in 32 bits. None if the block is damaged.
pub fn certificates(mut chain: &[u8]) -> Option<Vec<&[u8]>> {
    let mut list = Vec::new();
    while !chain.is_empty() {
        let (size, rest) = chain.split_first_chunk::<4>()?;
        let size = u32::from_le_bytes(*size) as usize;
        if size == 0 || size > rest.len() {
            return None;
        }
        list.push(&rest[..size]);
        chain = &rest[size..];
    }
    Some(list)
}

/// The code of `libtls::check_server` behind an error of `exchange`, if the
/// certificate of the server was the reason.
pub fn refusal(error: &str) -> Option<i32> {
    (-21..=-16).chain([-9]).find(|&code| libtls::reason(code) == error)
}

#[no_mangle]
extern "C" fn https_check(chain: *const u8, size: usize, name: *const core::ffi::c_char) -> i32 {
    // https.c passes its own buffer and the server name of the session.
    let (chain, name) = unsafe { (core::slice::from_raw_parts(chain, size), core::ffi::CStr::from_ptr(name)) };
    match (certificates(chain), name.to_str()) {
        (Some(list), Ok(name)) => libtls::check_server(&list, name),
        _ => -9,
    }
}
extern "C" fn read(s: *mut Socket, out: *mut u8, n: usize) -> i32 {
    let n = unsafe { (*s).read(core::slice::from_raw_parts_mut(out, n)) };
    if n <= 0 {
        -1
    } else {
        n
    }
}
extern "C" fn write(s: *mut Socket, data: *const u8, n: usize) -> i32 {
    let n = unsafe { (*s).write(core::slice::from_raw_parts(data, n)) };
    if n <= 0 {
        -1
    } else {
        n
    }
}

/// Send exactly one request and let the caller consume the response while
/// the socket and the TLS engine are alive. Never follow redirects here.
pub fn exchange<T>(
    host: &str,
    port: u16,
    secure: bool,
    req: &[u8],
    consume: impl FnOnce(&mut dyn FnMut(&mut [u8]) -> i32) -> Result<T>,
) -> Result<T> {
    exchange_with_timeouts(
        host,
        port,
        secure,
        req,
        Timeouts {
            resolve: u32::MAX,
            connect: 10000,
            send: 180000,
            receive: if cfg!(feature = "host") {
                10000
            } else {
                180000
            },
            total: 180000,
        },
        consume,
    )
}

pub fn exchange_with_timeouts<T>(
    host: &str,
    port: u16,
    secure: bool,
    req: &[u8],
    timeouts: Timeouts,
    consume: impl FnOnce(&mut dyn FnMut(&mut [u8]) -> i32) -> Result<T>,
) -> Result<T> {
    let mut connection = Connection::open(host, port, secure, timeouts, || true)?;
    connection.send(req)?;
    consume(&mut |buf| connection.read(buf))
}

/// One connection to one server, for one request after the other.
pub struct Connection {
    // The TLS state holds addresses of the socket and of the name. Both stay
    // in place while the connection is moved, and live as long as it.
    state: Zeroizing<Vec<u64>>,
    _name: String,
    socket: Box<Socket>,
    secure: bool,
}
impl Connection {
    /// While nothing arrives, `wanted` is asked every few seconds whether
    /// somebody still waits for the answer.
    pub fn open(host: &str, port: u16, secure: bool, timeouts: Timeouts, wanted: fn() -> bool) -> Result<Self> {
        if host.is_empty() || host.len() > 253 || host.bytes().any(|b| b <= 32 || b >= 127) {
            return Err("Invalid server name");
        }
        let mut socket = Box::new(Socket::connect(host, port, timeouts, wanted)?);
        let name = format!("{host}\0");
        let words = if secure { unsafe { https_tls_size() }.div_ceil(8) } else { 0 };
        let mut state = Zeroizing::new(vec![0u64; words]);
        if secure {
            let mut entropy = Zeroizing::new([0u8; 32]);
            native::entropy(&mut entropy)?;
            // The socket, state allocation and SNI name outlive all C calls.
            let started = unsafe {
                https_tls_init(state.as_mut_ptr(), name.as_ptr(), entropy.as_ptr(), &mut *socket, read, write)
            };
            if started != 1 {
                return Err("TLS handshake or authenticated write failed");
            }
        }
        Ok(Self { state, _name: name, socket, secure })
    }
    /// Recheck the caller's cancellation callback during idle native reads.
    /// This applies to subsequent reads, including those made by TLS.
    /// It does not interrupt connection setup, writes or an ongoing syscall.
    #[cfg(not(feature = "host"))]
    pub fn enable_interruptible_reads(&mut self) {
        self.socket.interruptible = true;
    }

    /// Credit an active native transfer with additional time after progress.
    /// Keep the original start, idle timeouts and cancellation callback.
    #[cfg(not(feature = "host"))]
    pub fn extend_total_timeout(&mut self, ms: u32) {
        self.socket.extend_total(ms);
    }

    /// Whether the next request may go over this connection, with new limits.
    pub fn reuse(&mut self, timeouts: Timeouts) -> bool {
        self.socket.renew(timeouts);
        self.socket.quiet()
    }
    pub fn send(&mut self, req: &[u8]) -> Result<()> {
        if self.secure {
            if unsafe { https_tls_send(self.state.as_mut_ptr(), req.as_ptr(), req.len()) } == 1 {
                return Ok(());
            }
            return Err(match unsafe { https_tls_refused(self.state.as_mut_ptr()) } {
                0 if unsafe { https_tls_lost(self.state.as_mut_ptr()) } != 0 => "Connection lost",
                0 => "TLS handshake or authenticated write failed",
                code => libtls::reason(code),
            });
        }
        let mut rest = req;
        while !rest.is_empty() {
            let n = self.socket.write(rest);
            if n <= 0 {
                return Err("HTTP write failed");
            }
            rest = &rest[n as usize..];
        }
        Ok(())
    }
    /// The number of bytes, 0 at the end, negative after an error.
    pub fn read(&mut self, buf: &mut [u8]) -> i32 {
        let n = if self.secure {
            unsafe { https_tls_read(self.state.as_mut_ptr(), buf.as_mut_ptr(), buf.len()) }
        } else {
            self.socket.read(buf)
        };
        if n < 0 && self.socket.late { TIMED_OUT } else { n }
    }
}
