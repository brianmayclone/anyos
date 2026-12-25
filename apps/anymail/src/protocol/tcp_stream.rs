// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Unified TCP/TLS stream for email protocols.
//!
//! Wraps `anyos_std::net::tcp_*` and libtls (pure Rust TLS) to provide
//! a single interface for plain and encrypted connections.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::net;

// ---------------------------------------------------------------------------
// TLS via libtls (pure Rust, replaces former BearSSL C FFI)
// ---------------------------------------------------------------------------

mod tls {
    use anyos_std::net;

    pub type TlsHandle = u32;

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

    fn tcp_recv(fd: u32, buf: &mut [u8]) -> i32 {
        let n = net::tcp_recv(fd, buf);
        if n == u32::MAX {
            -1
        } else {
            n as i32
        }
    }

    fn sleep(ms: u32) {
        anyos_std::process::sleep(ms);
    }

    fn random(buf: &mut [u8]) -> u32 {
        anyos_std::sys::random(buf) as u32
    }

    pub fn connect(fd: u32, host: &str) -> Result<TlsHandle, i32> {
        ensure_initialized();
        let handle = libtls::connect(fd, host);
        if handle > 0 {
            Ok(handle as TlsHandle)
        } else {
            Err(handle)
        }
    }

    pub fn send(handle: TlsHandle, data: &[u8]) -> i32 {
        libtls::send(handle, data)
    }

    pub fn recv(handle: TlsHandle, buf: &mut [u8]) -> i32 {
        libtls::recv(handle, buf)
    }

    pub fn close(handle: TlsHandle) {
        libtls::close(handle);
    }
}

// ---------------------------------------------------------------------------
// Connection Error
// ---------------------------------------------------------------------------

impl core::fmt::Display for ConnError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            ConnError::DnsFailure => "server name could not be resolved (DNS)",
            ConnError::ConnectFailed => "could not connect to the server",
            ConnError::TlsHandshakeFailed => "secure (TLS) connection could not be established",
            ConnError::Untrusted | ConnError::Trusted { .. } => anyos_std::i18n::t(
                "The identity of the server is not confirmed. If you trust it now, please try again.",
            ),
            ConnError::SendFailed => "sending data to the server failed",
            ConnError::RecvFailed => "receiving data from the server failed",
            ConnError::Timeout => "the server did not answer in time",
            ConnError::Closed => "the server closed the connection",
        })
    }
}

#[derive(Debug)]
pub enum ConnError {
    DnsFailure,
    ConnectFailed,
    TlsHandshakeFailed,
    /// The certificate was refused.
    Untrusted,
    /// The certificate was refused, then the user decided to trust the
    /// server. The connection is gone, a new one will work.
    Trusted { host: String, port: u16 },
    SendFailed,
    RecvFailed,
    Timeout,
    Closed,
}

/// Log a failed handshake. Asks the user if the certificate is the reason.
fn refused(host: &str, port: u16, code: i32) -> ConnError {
    if matches!(code, -9 | -10 | -21) || libtls::may_be_trusted(code) {
        crate::applog::error("", &alloc::format!("Certificate of {}:{} refused (error {})", host, port, code));
        if libtls::may_be_trusted(code) && crate::trust::offer(host) {
            return ConnError::Trusted { host: String::from(host), port };
        }
        return ConnError::Untrusted;
    }
    crate::applog::error(
        "",
        &alloc::format!("TLS handshake with {}:{} failed (error {}): the port may not speak TLS", host, port, code),
    );
    ConnError::TlsHandshakeFailed
}

// ---------------------------------------------------------------------------
// TcpStream
// ---------------------------------------------------------------------------

pub struct TcpStream {
    socket_id: u32,
    use_tls: bool,
    tls_handle: Option<tls::TlsHandle>,
    host: String,
    port: u16,
    /// Internal line-read buffer.
    read_buf: Vec<u8>,
    read_pos: usize,
    read_len: usize,
}

impl TcpStream {
    const BUF_SIZE: usize = 8192;

    /// Connect to host:port, optionally with TLS.
    pub fn connect(host: &str, port: u16, use_tls: bool) -> Result<Self, ConnError> {
        match Self::connect_once(host, port, use_tls) {
            Err(ConnError::Trusted { .. }) => Self::connect_once(host, port, use_tls),
            other => other,
        }
    }

    fn connect_once(host: &str, port: u16, use_tls: bool) -> Result<Self, ConnError> {
        // DNS resolve
        let mut ip = [0u8; 4];
        if let Some(lit) = parse_ipv4_literal(host) {
            // IP literals (e.g. the local test server) need no DNS lookup.
            ip = lit;
        } else if net::dns(host, &mut ip) != 0 {
            crate::applog::error("", &alloc::format!("DNS lookup for {} failed", host));
            return Err(ConnError::DnsFailure);
        }

        // TCP connect (10 second timeout)
        let sock = net::tcp_connect(&ip, port, 10000);
        if sock == u32::MAX {
            crate::applog::error(
                "",
                &alloc::format!(
                    "TCP connect to {} ({}.{}.{}.{}):{} failed (refused, unreachable or 10 s timeout)",
                    host, ip[0], ip[1], ip[2], ip[3], port
                ),
            );
            return Err(ConnError::ConnectFailed);
        }

        // TLS handshake if needed
        let tls_handle = if use_tls {
            match tls::connect(sock, host) {
                Ok(handle) => Some(handle),
                Err(code) => {
                    net::tcp_close(sock);
                    return Err(refused(host, port, code));
                }
            }
        } else {
            None
        };

        let mut read_buf = Vec::new();
        read_buf.resize(Self::BUF_SIZE, 0);

        Ok(Self {
            socket_id: sock,
            use_tls,
            tls_handle,
            host: String::from(host),
            port,
            read_buf,
            read_pos: 0,
            read_len: 0,
        })
    }

    /// Upgrade an existing plaintext connection to TLS (for STARTTLS).
    pub fn upgrade_to_tls(&mut self) -> Result<(), ConnError> {
        let handle = tls::connect(self.socket_id, &self.host)
            .map_err(|code| refused(&self.host, self.port, code))?;
        self.use_tls = true;
        self.tls_handle = Some(handle);
        // Clear read buffer after upgrade
        self.read_pos = 0;
        self.read_len = 0;
        Ok(())
    }

    /// Send raw bytes.
    pub fn send(&self, data: &[u8]) -> Result<usize, ConnError> {
        if self.use_tls {
            let handle = self.tls_handle.ok_or(ConnError::TlsHandshakeFailed)?;
            let n = tls::send(handle, data);
            if n < 0 {
                return Err(ConnError::SendFailed);
            }
            Ok(n as usize)
        } else {
            let n = net::tcp_send(self.socket_id, data);
            if n == u32::MAX {
                return Err(ConnError::SendFailed);
            }
            Ok(n as usize)
        }
    }

    /// Receive raw bytes.
    pub fn recv(&self, buf: &mut [u8]) -> Result<usize, ConnError> {
        if self.use_tls {
            let handle = self.tls_handle.ok_or(ConnError::TlsHandshakeFailed)?;
            let n = tls::recv(handle, buf);
            if n < 0 {
                return Err(ConnError::RecvFailed);
            }
            if n == 0 {
                return Err(ConnError::Closed);
            }
            Ok(n as usize)
        } else {
            let n = net::tcp_recv(self.socket_id, buf);
            if n == u32::MAX {
                return Err(ConnError::RecvFailed);
            }
            if n == 0 {
                return Err(ConnError::Closed);
            }
            Ok(n as usize)
        }
    }

    /// Send a line (appends \r\n).
    pub fn send_line(&self, line: &str) -> Result<(), ConnError> {
        let mut data = Vec::with_capacity(line.len() + 2);
        data.extend_from_slice(line.as_bytes());
        data.push(b'\r');
        data.push(b'\n');
        self.send_all(&data)
    }

    /// Send all bytes (retry until complete).
    pub fn send_all(&self, data: &[u8]) -> Result<(), ConnError> {
        let mut sent = 0;
        while sent < data.len() {
            let n = self.send(&data[sent..])?;
            if n == 0 {
                return Err(ConnError::SendFailed);
            }
            sent += n;
        }
        Ok(())
    }

    /// Read a single line (terminated by \r\n or \n).
    /// Returns the line without the trailing newline.
    pub fn recv_line(&mut self) -> Result<String, ConnError> {
        let mut line = Vec::with_capacity(512);

        loop {
            // Check buffered data for newline
            while self.read_pos < self.read_len {
                let b = self.read_buf[self.read_pos];
                self.read_pos += 1;

                if b == b'\n' {
                    // Strip trailing \r
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    // Try UTF-8 first, fall back to Latin-1
                    return Ok(match core::str::from_utf8(&line) {
                        Ok(s) => String::from(s),
                        Err(_) => {
                            // Latin-1 fallback: decode each byte as Unicode code point
                            let mut s = String::with_capacity(line.len());
                            for &b in &line {
                                s.push(b as char);
                            }
                            s
                        }
                    });
                }

                line.push(b);

                // Safety limit
                if line.len() > 65536 {
                    return Ok(match core::str::from_utf8(&line) {
                        Ok(s) => String::from(s),
                        Err(_) => {
                            // Latin-1 fallback
                            let mut s = String::with_capacity(line.len());
                            for &b in &line {
                                s.push(b as char);
                            }
                            s
                        }
                    });
                }
            }

            // Need more data
            self.read_pos = 0;
            self.read_len = 0;

            let n = if self.use_tls {
                let handle = self.tls_handle.ok_or(ConnError::TlsHandshakeFailed)?;
                let r = tls::recv(handle, &mut self.read_buf);
                if r < 0 {
                    return Err(ConnError::RecvFailed);
                }
                r as usize
            } else {
                // Retry with timeout for non-blocking recv
                let mut retries = 0;
                let mut n;
                loop {
                    n = net::tcp_recv(self.socket_id, &mut self.read_buf);
                    if n != 0 {
                        break;
                    }
                    anyos_std::process::sleep(1);
                    retries += 1;
                    if retries > 10000 {
                        return Err(ConnError::Timeout);
                    }
                }
                if n == u32::MAX {
                    return Err(ConnError::RecvFailed);
                }
                n as usize
            };

            if n == 0 {
                // Connection closed - return what we have
                if !line.is_empty() {
                    return Ok(String::from(core::str::from_utf8(&line).unwrap_or("")));
                }
                return Err(ConnError::Closed);
            }

            self.read_len = n;
        }
    }

    /// Read all available data until connection closes or a pattern is found.
    /// Useful for reading multi-line responses terminated by a marker.
    pub fn recv_until_marker(&mut self, marker: &str) -> Result<String, ConnError> {
        let mut response = String::new();

        loop {
            let line = self.recv_line()?;
            response.push_str(&line);
            response.push('\n');

            if line == marker || line.starts_with(marker) {
                break;
            }
        }

        Ok(response)
    }

    /// Read exactly `n` bytes from the stream.
    pub fn recv_exact(&mut self, count: usize) -> Result<Vec<u8>, ConnError> {
        let mut data = Vec::with_capacity(count);
        let mut remaining = count;

        // First, drain buffered data
        while remaining > 0 && self.read_pos < self.read_len {
            data.push(self.read_buf[self.read_pos]);
            self.read_pos += 1;
            remaining -= 1;
        }

        // Read more from socket
        while remaining > 0 {
            let mut buf = [0u8; 4096];
            let to_read = remaining.min(buf.len());
            let n = if self.use_tls {
                let handle = self.tls_handle.ok_or(ConnError::TlsHandshakeFailed)?;
                let r = tls::recv(handle, &mut buf[..to_read]);
                if r < 0 {
                    return Err(ConnError::RecvFailed);
                }
                r as usize
            } else {
                let r = net::tcp_recv(self.socket_id, &mut buf[..to_read]);
                if r == u32::MAX {
                    return Err(ConnError::RecvFailed);
                }
                r as usize
            };

            if n == 0 {
                break;
            }

            data.extend_from_slice(&buf[..n]);
            remaining -= n;
        }

        Ok(data)
    }

    /// Wait until data can be read (buffered or on the socket). Returns
    /// `Ok(false)` after `timeout_ms` without data and `Err(Closed)` when the
    /// peer hung up. Used by IMAP IDLE so a thread can wait without blocking
    /// in a TLS read.
    pub fn wait_readable(&self, timeout_ms: u32) -> Result<bool, ConnError> {
        if self.read_pos < self.read_len {
            return Ok(true);
        }
        let mut waited = 0u32;
        loop {
            let avail = net::tcp_recv_available(self.socket_id);
            if avail == u32::MAX - 1 {
                return Err(ConnError::Closed);
            }
            if avail == u32::MAX {
                return Err(ConnError::RecvFailed);
            }
            if avail > 0 {
                return Ok(true);
            }
            if waited >= timeout_ms {
                return Ok(false);
            }
            anyos_std::process::sleep(100);
            waited += 100;
        }
    }

    /// Close the connection.
    pub fn close(&mut self) {
        if let Some(handle) = self.tls_handle.take() {
            tls::close(handle);
        }
        self.use_tls = false;
        net::tcp_close(self.socket_id);
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        self.close();
    }
}

/// Parse a dotted IPv4 address; `localhost` maps to 127.0.0.1.
fn parse_ipv4_literal(host: &str) -> Option<[u8; 4]> {
    let host = host.trim();
    if host.eq_ignore_ascii_case("localhost") {
        return Some([127, 0, 0, 1]);
    }
    let mut out = [0u8; 4];
    let mut n = 0;
    for part in host.split('.') {
        if n >= 4 || part.is_empty() || part.len() > 3 {
            return None;
        }
        out[n] = part.parse::<u8>().ok()?;
        n += 1;
    }
    if n == 4 { Some(out) } else { None }
}
