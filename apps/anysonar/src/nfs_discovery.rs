//! Bounded ONC RPC portmapper/mountd EXPORT discovery (no mount side effects).
use crate::util;
use anyos_std::net;
use anyos_std::{String, Vec};
const LIMIT: usize = 128 * 1024;
fn word(v: &mut Vec<u8>, n: u32) {
    v.extend_from_slice(&n.to_be_bytes());
}
struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}
impl<'a> Reader<'a> {
    fn word(&mut self) -> Result<u32, String> {
        let s = self
            .b
            .get(self.p..self.p + 4)
            .ok_or_else(|| String::from("RPC truncated"))?;
        self.p += 4;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn opaque(&mut self, max: usize) -> Result<&'a [u8], String> {
        let n = self.word()? as usize;
        if n > max {
            return Err(String::from("RPC field too large"));
        }
        let s = self
            .b
            .get(self.p..self.p + n)
            .ok_or_else(|| String::from("RPC truncated"))?;
        self.p = self
            .p
            .checked_add((n + 3) & !3)
            .ok_or_else(|| String::from("RPC overflow"))?;
        if self.p > self.b.len() {
            return Err(String::from("RPC padding truncated"));
        }
        Ok(s)
    }
    fn boolean(&mut self) -> Result<bool, String> {
        match self.word()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(String::from("RPC invalid boolean")),
        }
    }
}
fn read_exact(fd: u32, b: &mut [u8], started: u32) -> Result<(), String> {
    let mut pos = 0;
    while pos < b.len() {
        if anyos_std::sys::uptime_ms().wrapping_sub(started) >= 1800 {
            return Err(String::from("RPC timeout"));
        }
        let n = net::tcp_recv_available(fd);
        if n >= u32::MAX - 1 {
            return Err(String::from("RPC connection closed"));
        }
        if n == 0 {
            util::sleep(5);
            continue;
        }
        let end = b.len().min(pos + n as usize);
        let got = net::tcp_recv(fd, &mut b[pos..end]);
        if got == 0 || got == u32::MAX {
            return Err(String::from("RPC read failed"));
        }
        pos += got as usize;
    }
    Ok(())
}
fn call(
    ip: [u8; 4],
    port: u16,
    program: u32,
    version: u32,
    procedure: u32,
    args: &[u32],
) -> Result<Vec<u8>, String> {
    let fd = net::tcp_connect(&ip, port, 650);
    if fd == u32::MAX {
        return Err(String::from("RPC server unreachable"));
    }
    let result = (|| {
        let xid = 0x534e4653;
        let mut msg = Vec::new();
        for n in [xid, 0, 2, program, version, procedure, 0, 0, 0, 0] {
            word(&mut msg, n);
        }
        for n in args {
            word(&mut msg, *n);
        }
        let mut frame = Vec::new();
        word(&mut frame, 0x80000000 | msg.len() as u32);
        frame.extend_from_slice(&msg);
        let started = anyos_std::sys::uptime_ms();
        let mut sent = 0;
        while sent < frame.len() {
            if anyos_std::sys::uptime_ms().wrapping_sub(started) >= 1800 {
                return Err(String::from("RPC send timeout"));
            }
            let n = net::tcp_send(fd, &frame[sent..]);
            if n == u32::MAX {
                return Err(String::from("RPC send failed"));
            }
            sent += n as usize;
            if n == 0 {
                util::sleep(5);
            }
        }
        let mut reply = Vec::new();
        for _ in 0..64 {
            let mut h = [0; 4];
            read_exact(fd, &mut h, started)?;
            let mark = u32::from_be_bytes(h);
            let n = (mark & 0x7fffffff) as usize;
            if n > LIMIT - reply.len() {
                return Err(String::from("RPC reply too large"));
            }
            let old = reply.len();
            reply.resize(old + n, 0);
            read_exact(fd, &mut reply[old..], started)?;
            if mark & 0x80000000 != 0 {
                let mut r = Reader { b: &reply, p: 0 };
                if r.word()? != xid || r.word()? != 1 || r.word()? != 0 {
                    return Err(String::from("RPC rejected"));
                }
                r.word()?;
                r.opaque(4096)?;
                if r.word()? != 0 {
                    return Err(String::from("RPC procedure unavailable"));
                }
                return Ok(reply[r.p..].to_vec());
            }
        }
        Err(String::from("RPC fragment limit"))
    })();
    net::tcp_close(fd);
    result
}
pub fn parse_exports(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut r = Reader { b: bytes, p: 0 };
    let mut out = Vec::new();
    let mut nodes = 0;
    while r.boolean()? {
        nodes += 1;
        if nodes > 256 {
            return Err(String::from("NFS export limit"));
        }
        let path = core::str::from_utf8(r.opaque(4096)?)
            .map_err(|_| String::from("NFS path is not UTF-8"))?;
        if !path.starts_with('/') || path.chars().any(|c| c.is_control()) {
            return Err(String::from("Invalid NFS export path"));
        }
        let path = String::from(path);
        let mut groups = 0;
        while r.boolean()? {
            groups += 1;
            if groups > 1024 {
                return Err(String::from("NFS group limit"));
            }
            r.opaque(1024)?;
        }
        if !out.contains(&path) {
            out.push(path);
        }
    }
    if r.p != bytes.len() {
        return Err(String::from("NFS trailing data"));
    }
    Ok(out)
}
/// Lists advertised mountd exports. NFSv4-only servers may not expose mountd.
pub fn exports(ip: [u8; 4]) -> Result<Vec<String>, String> {
    for version in [3, 1] {
        let reply = match call(ip, 111, 100000, 2, 3, &[100005, version, 6, 0]) {
            Ok(r) => r,
            Err(e) => return Err(e),
        };
        let mut r = Reader { b: &reply, p: 0 };
        let port = r.word()?;
        if port == 0 {
            continue;
        }
        if port > 65535 {
            return Err(String::from("Invalid mountd port"));
        }
        return parse_exports(&call(ip, port as u16, 100005, version, 5, &[])?);
    }
    Err(String::from(
        "Keine mountd-Exportliste (NFSv4-only möglich)",
    ))
}
