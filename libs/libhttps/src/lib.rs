//! Single-connection transport for native HTTP clients. The TLS path
//! requires a trusted chain, a matching host name and a valid clock.
//! Response framing and any redirect policy belong to the caller.
#![no_std]
extern crate alloc;
#[cfg(feature = "host")]
extern crate std;
use alloc::{format, vec};
use zeroize::Zeroizing;
pub type Result<T> = core::result::Result<T, &'static str>;

/// Budgets in milliseconds. DNS is a blocking native operation, so a
/// resolver overrun can only be reported when the lookup returns.
#[derive(Clone, Copy)]
pub struct Timeouts {
    pub resolve: u32,
    pub connect: u32,
    pub send: u32,
    pub receive: u32,
}

type Handle = *mut u64;
extern "C" {
    fn https_tls_size() -> usize;
    fn https_tls_init(
        state: Handle,
        name: *const u8,
        entropy: *const u8,
        days: u32,
        seconds: u32,
        ctx: *mut Socket,
        rd: extern "C" fn(*mut Socket, *mut u8, usize) -> i32,
        wr: extern "C" fn(*mut Socket, *const u8, usize) -> i32,
    ) -> i32;
    fn https_tls_send(state: Handle, buf: *const u8, len: usize) -> i32;
    fn https_tls_read(state: Handle, buf: *mut u8, len: usize) -> i32;
}

#[cfg(not(feature = "host"))]
mod native {
    use crate::Result;
    use anyos_std::{net, process, sys};
    pub struct Socket(u32, u32, super::Timeouts);
    impl Drop for Socket {
        fn drop(&mut self) {
            net::tcp_close(self.0);
        }
    }
    impl Socket {
        pub fn connect(host: &str, port: u16, timeouts: super::Timeouts) -> Result<Self> {
            let start = sys::uptime_ms();
            let mut ip = [127, 0, 0, 1];
            if let Ok(addr) = host.parse::<core::net::Ipv4Addr>() {
                ip = addr.octets();
            } else if net::dns(host, &mut ip) != 0 {
                return Err("DNS lookup failed");
            }
            if sys::uptime_ms().wrapping_sub(start) >= timeouts.resolve {
                return Err("Timeout");
            }
            let fd = net::tcp_connect(&ip, port, timeouts.connect);
            if fd == u32::MAX {
                return Err("Cannot connect to server");
            }
            Ok(Self(fd, sys::uptime_ms(), timeouts))
        }
        pub fn write(&mut self, data: &[u8]) -> i32 {
            if sys::uptime_ms().wrapping_sub(self.1) > self.2.send {
                return -1;
            }
            net::tcp_send(self.0, &data[..data.len().min(8192)]) as i32
        }
        pub fn read(&mut self, out: &mut [u8]) -> i32 {
            while sys::uptime_ms().wrapping_sub(self.1) < self.2.receive {
                let n = net::tcp_recv(self.0, out);
                if n != u32::MAX {
                    return n as i32;
                }
                match net::tcp_recv_available(self.0) {
                    u32::MAX => break,
                    0xffff_fffe => return 0,
                    0 => process::sleep(20),
                    _ => {}
                }
            }
            -1
        }
    }
    pub fn clock_and_entropy(entropy: &mut [u8; 32]) -> Result<(u32, u32)> {
        let mut d = [0u8; 8];
        if sys::random(entropy) != 32 || sys::time(&mut d) != 0 {
            return Err("TLS needs clock and entropy");
        }
        let y = u16::from_le_bytes([d[0], d[1]]) as u32;
        let leap = |year: u32| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let months = [
            31,
            28 + leap(y) as u8,
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        if !(2020..=9999).contains(&y)
            || !(1..=12).contains(&d[2])
            || d[3] == 0
            || d[3] > months[d[2] as usize - 1]
            || d[4] > 23
            || d[5] > 59
            || d[6] > 59
        {
            return Err("Invalid system clock");
        }
        let prior = y - 1;
        let days = 366 + prior * 365 + prior / 4 - prior / 100
            + prior / 400
            + months[..d[2] as usize - 1]
                .iter()
                .map(|&m| m as u32)
                .sum::<u32>()
            + d[3] as u32
            - 1;
        Ok((days, d[4] as u32 * 3600 + d[5] as u32 * 60 + d[6] as u32))
    }
}
#[cfg(feature = "host")]
mod native {
    use crate::Result;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    pub struct Socket(TcpStream);
    impl Socket {
        pub fn connect(host: &str, port: u16, timeouts: super::Timeouts) -> Result<Self> {
            let stream = TcpStream::connect((host, port)).map_err(|_| "connect")?;
            stream
                .set_read_timeout(Some(Duration::from_millis(timeouts.receive as u64)))
                .map_err(|_| "timeout")?;
            stream
                .set_write_timeout(Some(Duration::from_millis(timeouts.send as u64)))
                .map_err(|_| "timeout")?;
            Ok(Self(stream))
        }
        pub fn read(&mut self, data: &mut [u8]) -> i32 {
            self.0.read(data).map(|n| n as i32).unwrap_or(-1)
        }
        pub fn write(&mut self, data: &[u8]) -> i32 {
            self.0.write(data).map(|n| n as i32).unwrap_or(-1)
        }
    }
    pub fn clock_and_entropy(random: &mut [u8; 32]) -> Result<(u32, u32)> {
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(random))
            .map_err(|_| "rng")?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock")?
            .as_secs();
        Ok(((now / 86400) as u32 + 719528, (now % 86400) as u32))
    }
}
use native::Socket;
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
    if host.is_empty() || host.len() > 253 || host.bytes().any(|b| b <= 32 || b >= 127) {
        return Err("Invalid server name");
    }
    let mut socket = Socket::connect(host, port, timeouts)?;
    let name = format!("{host}\0");
    let mut state = Zeroizing::new(vec![
        0u64;
        if secure {
            unsafe { https_tls_size() }.div_ceil(8)
        } else {
            0
        }
    ]);
    if secure {
        let mut entropy = Zeroizing::new([0u8; 32]);
        let (days, sec) = native::clock_and_entropy(&mut entropy)?;
        // The socket, state allocation and SNI name outlive all C calls.
        if unsafe {
            https_tls_init(
                state.as_mut_ptr(),
                name.as_ptr(),
                entropy.as_ptr(),
                days,
                sec,
                &mut socket,
                read,
                write,
            )
        } != 1
            || unsafe { https_tls_send(state.as_mut_ptr(), req.as_ptr(), req.len()) } != 1
        {
            return Err("TLS handshake or authenticated write failed");
        }
    } else {
        let mut rest = req;
        while !rest.is_empty() {
            let n = socket.write(rest);
            if n <= 0 {
                return Err("HTTP write failed");
            }
            rest = &rest[n as usize..];
        }
    }
    consume(&mut |buf| {
        if secure {
            unsafe { https_tls_read(state.as_mut_ptr(), buf.as_mut_ptr(), buf.len()) }
        } else {
            socket.read(buf)
        }
    })
}
