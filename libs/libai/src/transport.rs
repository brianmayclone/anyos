//! Single-origin HTTP POSTs. Cloud secrets never go through the local adapter
//! or a redirect. The TLS engine authenticates the peer before writing data.
use crate::{Profile, Provider, Result};
use alloc::{format, string::String, vec, vec::Vec};
use zeroize::Zeroizing;

const MAX_RESPONSE: usize = 1024 * 1024;
type Handle = *mut u64;
extern "C" {
    fn ai_tls_size() -> usize;
    fn ai_tls_init(
        state: Handle,
        name: *const u8,
        entropy: *const u8,
        days: u32,
        seconds: u32,
        ctx: *mut Socket,
        rd: extern "C" fn(*mut Socket, *mut u8, usize) -> i32,
        wr: extern "C" fn(*mut Socket, *const u8, usize) -> i32,
    ) -> i32;
    fn ai_tls_send(state: Handle, buf: *const u8, len: usize) -> i32;
    fn ai_tls_read(state: Handle, buf: *mut u8, len: usize) -> i32;
}

#[cfg(not(feature = "host"))]
mod native {
    use crate::Result;
    use anyos_std::{net, process, sys};
    pub struct Socket(u32, u32);
    impl Drop for Socket {
        fn drop(&mut self) {
            net::tcp_close(self.0);
        }
    }
    impl Socket {
        pub fn connect(host: &str, port: u16) -> Result<Self> {
            let mut ip = [127, 0, 0, 1];
            if host != "127.0.0.1" && net::dns(host, &mut ip) != 0 {
                return Err("DNS lookup failed");
            }
            let fd = net::tcp_connect(&ip, port, 10000);
            if fd == u32::MAX {
                return Err("Cannot connect to inference service");
            }
            Ok(Self(fd, sys::uptime_ms()))
        }
        pub fn write(&mut self, data: &[u8]) -> i32 {
            if sys::uptime_ms().wrapping_sub(self.1) > 180000 {
                return -1;
            }
            net::tcp_send(self.0, &data[..data.len().min(8192)]) as i32
        }
        pub fn read(&mut self, out: &mut [u8]) -> i32 {
            while sys::uptime_ms().wrapping_sub(self.1) < 180000 {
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
        pub fn connect(host: &str, port: u16) -> Result<Self> {
            let stream = TcpStream::connect((host, port)).map_err(|_| "connect")?;
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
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

fn transact(host: &str, port: u16, secure: bool, req: &[u8]) -> Result<(u16, String)> {
    let mut socket = Socket::connect(host, port)?;
    let name = format!("{host}\0");
    let mut state = Zeroizing::new(vec![
        0u64;
        if secure {
            unsafe { ai_tls_size() }.div_ceil(8)
        } else {
            0
        }
    ]);
    if secure {
        let mut entropy = Zeroizing::new([0u8; 32]);
        let (days, sec) = native::clock_and_entropy(&mut entropy)?;
        // The socket, state allocation and SNI name outlive all C calls.
        if unsafe {
            ai_tls_init(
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
            || unsafe { ai_tls_send(state.as_mut_ptr(), req.as_ptr(), req.len()) } != 1
        {
            return Err("TLS handshake or authenticated write failed");
        }
    } else {
        let mut rest = req;
        while !rest.is_empty() {
            let n = socket.write(rest);
            if n <= 0 {
                return Err("Local write failed");
            }
            rest = &rest[n as usize..];
        }
    }
    let mut r = Reader {
        buf: [0; 4096],
        start: 0,
        end: 0,
        total: 0,
        recv: |buf: &mut [u8]| {
            if secure {
                unsafe { ai_tls_read(state.as_mut_ptr(), buf.as_mut_ptr(), buf.len()) }
            } else {
                socket.read(buf)
            }
        },
    };
    r.response()
}

struct Reader<F> {
    buf: [u8; 4096],
    start: usize,
    end: usize,
    total: usize,
    recv: F,
}
impl<F: FnMut(&mut [u8]) -> i32> Reader<F> {
    fn byte(&mut self) -> Result<u8> {
        if self.start == self.end {
            let n = (self.recv)(&mut self.buf);
            if n <= 0 {
                return Err("Incomplete HTTP response");
            }
            self.start = 0;
            self.end = n as usize;
        }
        self.total += 1;
        if self.total > MAX_RESPONSE {
            return Err("Response too large");
        }
        self.start += 1;
        Ok(self.buf[self.start - 1])
    }
    fn line(&mut self) -> Result<String> {
        let mut line = Vec::new();
        loop {
            let c = self.byte()?;
            if c == b'\r' && self.byte()? == b'\n' {
                break;
            }
            if c < 32 && c != b'\t' || line.len() >= 8192 {
                return Err("Invalid HTTP header");
            }
            line.push(c);
        }
        String::from_utf8(line).map_err(|_| "Invalid HTTP header")
    }
    fn response(&mut self) -> Result<(u16, String)> {
        let status = self.line()?;
        let mut fields = status.split_ascii_whitespace();
        if !matches!(fields.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
            return Err("Invalid response");
        }
        let code = fields
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or("Missing status")?;
        if code != 200 {
            return Ok((code, String::new()));
        }
        let (mut length, mut chunked) = (None, false);
        loop {
            let line = self.line()?;
            if line.is_empty() {
                break;
            }
            let (k, v) = line.split_once(':').ok_or("Missing header value")?;
            if k.eq_ignore_ascii_case("content-length") {
                if length.is_some() || chunked {
                    return Err("Ambiguous response");
                }
                length = Some(v.trim().parse::<usize>().map_err(|_| "Invalid length")?);
            } else if k.eq_ignore_ascii_case("transfer-encoding") {
                if length.is_some() || chunked || !v.trim().eq_ignore_ascii_case("chunked") {
                    return Err("Unsupported transfer");
                }
                chunked = true;
            }
        }
        let mut out = Vec::new();
        loop {
            let count = if chunked {
                let line = self.line()?;
                usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                    .map_err(|_| "Invalid chunk")?
            } else {
                length.ok_or("Missing response length")?
            };
            if count > MAX_RESPONSE - self.total {
                return Err("Response too large");
            }
            for _ in 0..count {
                out.push(self.byte()?)
            }
            if !chunked {
                break;
            }
            if count == 0 {
                while !self.line()?.is_empty() {}
                break;
            }
            if !self.line()?.is_empty() {
                return Err("Invalid chunk ending");
            }
        }
        Ok((code, String::from_utf8(out).map_err(|_| "Invalid UTF-8")?))
    }
}

pub fn check(provider: Provider) -> Result<u16> {
    let host = provider.cloud_host().ok_or("Use a cloud provider")?;
    let request = format!("GET /v1/models HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    transact(host, 443, true, request.as_bytes()).map(|r| r.0)
}

pub(crate) fn post(profile: &Profile, key: &str, body: &str) -> Result<String> {
    let secure = profile.provider.cloud_host().is_some();
    let host = profile.provider.cloud_host().unwrap_or("127.0.0.1");
    let port = if secure { 443 } else { profile.port };
    let (path, auth) = match profile.provider {
        Provider::OpenAI => ("/v1/responses", format!("Authorization: Bearer {key}\r\n")),
        Provider::Claude => (
            "/v1/messages",
            format!("x-api-key: {key}\r\nanthropic-version: 2023-06-01\r\n"),
        ),
        Provider::Local => ("/v1/chat/completions", String::new()),
        Provider::Native => return Err("Native models use no network"),
    };
    let auth = Zeroizing::new(auth);
    let req=Zeroizing::new(format!("POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n{}Content-Length: {}\r\n\r\n{body}",auth.as_str(),body.len()));
    match transact(host, port, secure, req.as_bytes())? {
        (200, s) => Ok(s),
        (401 | 403, _) => Err("Access denied. Check the API key and model"),
        (429, _) => Err("Provider rate or quota limit"),
        (404, _) => Err("Model or API unavailable"),
        _ => Err("Inference request failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn response(mut data: &[u8]) -> Result<(u16, String)> {
        Reader {
            buf: [0; 4096],
            start: 0,
            end: 0,
            total: 0,
            recv: |buf: &mut [u8]| {
                let n = data.len().min(3);
                buf[..n].copy_from_slice(&data[..n]);
                data = &data[n..];
                n as i32
            },
        }
        .response()
    }
    #[test]
    fn fragmented() {
        assert_eq!(response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n3;foo=1\r\nllo\r\n0\r\n\r\n").unwrap().1,"hello");
        assert!(response(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nx").is_err());
        assert!(response(
            b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nx"
        )
        .is_err());
        assert_eq!(
            response(b"HTTP/1.1 302 Found\r\nLocation: https://example.com/\r\n\r\n")
                .unwrap()
                .0,
            302
        );
    }
    #[test]
    #[ignore = "real unauthenticated HTTPS only"]
    fn handshake() {
        for p in [Provider::OpenAI, Provider::Claude] {
            let code = check(p).unwrap();
            std::println!("{p:?} unauthenticated {code}");
            assert!(matches!(code, 401 | 403));
        }
    }
}
