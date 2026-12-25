//! The way to a server, with or without TLS.
use alloc::{format, string::String};
use core::net::{Ipv4Addr, Ipv6Addr};
use core::sync::atomic::{AtomicU32, Ordering};

use anyos_std::{net, process, sys};
use libhttpwire::url::Url;

use crate::options::Options;
use crate::Fail;

const FAILED: u32 = u32::MAX;
/// The other side has ended the connection.
const ENDED: u32 = u32::MAX - 1;
const CONNECT_TIME: u32 = 60_000;

/// A moment after which nothing is waited for: its start, and how long. No
/// length means no limit.
struct Limit(AtomicU32, AtomicU32);
/// For the whole transfer, and for connecting.
static WHOLE: Limit = Limit(AtomicU32::new(0), AtomicU32::new(0));
static CONNECT: Limit = Limit(AtomicU32::new(0), AtomicU32::new(0));

impl Limit {
    fn set(&self, length: Option<u32>) {
        self.0.store(sys::uptime_ms(), Ordering::Relaxed);
        self.1.store(length.unwrap_or(0), Ordering::Relaxed);
    }
    fn left(&self) -> u32 {
        match self.1.load(Ordering::Relaxed) {
            0 => u32::MAX,
            length => length.saturating_sub(sys::uptime_ms().wrapping_sub(self.0.load(Ordering::Relaxed))),
        }
    }
}

pub fn begin(max_time: Option<u32>) {
    WHOLE.set(max_time);
}

fn left() -> u32 {
    WHOLE.left().min(CONNECT.left())
}

fn late() -> Fail {
    Fail::new(28, "The operation timed out")
}

fn receive(socket: u32, buf: &mut [u8]) -> i32 {
    let mut rounds = 0;
    loop {
        match net::tcp_recv_available(socket) {
            FAILED => return -1,
            ENDED => return 0,
            0 => {}
            there => {
                let part = (there as usize).min(buf.len());
                match net::tcp_recv(socket, &mut buf[..part]) {
                    FAILED => {}
                    n => return n as i32,
                }
            }
        }
        if left() == 0 {
            return -1;
        }
        // Answers often come at once.
        rounds += 1;
        if rounds < 20 { process::yield_cpu() } else { process::sleep(1) }
    }
}

fn send(socket: u32, data: &[u8]) -> i32 {
    match net::tcp_send(socket, data) {
        FAILED => -1,
        n => n as i32,
    }
}

fn random(buf: &mut [u8]) -> u32 {
    sys::random(buf)
}

pub struct Connection {
    socket: u32,
    tls: Option<u32>,
    pub address: String,
}

enum Address {
    V4([u8; 4]),
    V6([u8; 16]),
}

fn find(host: &str, o: &Options) -> Option<Address> {
    let mut v4 = [0; 4];
    let mut v6 = [0; 16];
    if let Ok(address) = host.parse::<Ipv4Addr>() {
        return Some(Address::V4(address.octets()));
    }
    if let Ok(address) = host.parse::<Ipv6Addr>() {
        return Some(Address::V6(address.octets()));
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Some(Address::V4([127, 0, 0, 1]));
    }
    if !o.only_v6 && net::dns(host, &mut v4) == 0 {
        return Some(Address::V4(v4));
    }
    (!o.only_v4 && net::dns6(host, &mut v6) == 0).then_some(Address::V6(v6))
}

impl Connection {
    pub fn open(url: &Url, o: &Options) -> Result<Connection, Fail> {
        CONNECT.set(Some(o.connect_time.unwrap_or(CONNECT_TIME)));
        let result = Self::connect(url, o);
        CONNECT.set(None);
        result
    }

    fn connect(url: &Url, o: &Options) -> Result<Connection, Fail> {
        let host = &url.host;
        let address = find(host, o).ok_or_else(|| Fail::new(6, format!("Could not resolve host: {host}")))?;
        let time = left().max(1);
        let (socket, address) = match address {
            Address::V4(ip) => (net::tcp_connect(&ip, url.port, time), format!("{}", Ipv4Addr::from(ip))),
            Address::V6(ip) => (net::tcp_connect_v6(&ip, url.port, time), format!("{}", Ipv6Addr::from(ip))),
        };
        if socket == FAILED {
            return Err(if left() == 0 { late() } else { Fail::new(7, format!("Failed to connect to {host} port {}", url.port)) });
        }
        let mut connection = Connection { socket, tls: None, address };
        if url.https {
            libtls::set_transport(send, receive, process::sleep, random);
            // Without a check only where the user says so, and only this time.
            let handle = if o.insecure { libtls::connect_to_inspect(socket, host) } else { libtls::connect(socket, host) };
            if handle < 0 {
                if left() == 0 {
                    return Err(late());
                }
                let trust = libtls::may_be_trusted(handle);
                let hint = if trust { "\nTo trust it anyway, add the server under Settings > Certificates." } else { "" };
                // -9 to -21 speak about the certificate.
                let code = if (-21..=-16).contains(&handle) || matches!(handle, -9 | -10) { 60 } else { 35 };
                return Err(Fail::new(code, format!("{host}: {}{hint}", libtls::reason(handle))));
            }
            connection.tls = Some(handle as u32);
        }
        Ok(connection)
    }

    pub fn send(&self, mut data: &[u8]) -> Result<(), Fail> {
        while !data.is_empty() {
            if left() == 0 {
                return Err(late());
            }
            let part = &data[..data.len().min(16 * 1024)];
            let n = match self.tls {
                Some(handle) => libtls::send(handle, part),
                None => send(self.socket, part),
            };
            match n {
                0 => process::sleep(1),
                n if n > 0 && n as usize <= part.len() => data = &data[n as usize..],
                _ => return Err(Fail::new(55, "Failed sending data to the server")),
            }
        }
        Ok(())
    }

    /// Nothing at the end of the connection.
    pub fn receive(&self, buf: &mut [u8]) -> Result<usize, Fail> {
        if left() == 0 {
            return Err(late());
        }
        let n = match self.tls {
            Some(handle) => libtls::recv(handle, buf),
            None => receive(self.socket, buf),
        };
        match n {
            n if n >= 0 => Ok(n as usize),
            _ if left() == 0 => Err(late()),
            _ => Err(Fail::new(56, "Failure when receiving data from the server")),
        }
    }

    pub fn about(&self) -> String {
        self.tls.map(libtls::negotiated).unwrap_or_default()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(handle) = self.tls {
            libtls::close(handle);
        }
        net::tcp_close(self.socket);
    }
}
