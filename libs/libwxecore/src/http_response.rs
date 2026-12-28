//! Bounded HTTP/1.x framing for a single WinHTTP request. A normal
//! response is a header record, length-prefixed body segments and zero.
//! The caller can distinguish a failed or truncated body from clean EOF.
//! After an answer that leaves the connection usable, KEPT stands in place of
//! the zero.
use alloc::vec::Vec;
type Result<T> = core::result::Result<T, &'static str>;

pub const KEPT: u32 = u32::MAX - 2;

struct Input<'a> {
    recv: &'a mut dyn FnMut(&mut [u8]) -> i32,
    data: [u8; 8192],
    pos: usize,
    end: usize,
}
impl Input<'_> {
    fn available(&mut self) -> Result<bool> {
        if self.pos == self.end {
            let n = (self.recv)(&mut self.data);
            if n < 0 || n as usize > self.data.len() {
                return Err("Read failed");
            }
            self.pos = 0;
            self.end = n as usize;
        }
        Ok(self.pos < self.end)
    }
    fn line(&mut self, data: &mut Vec<u8>) -> Result<()> {
        while data.len() < 65536 && self.available()? {
            let b = self.data[self.pos];
            self.pos += 1;
            data.push(b);
            if b == b'\n' {
                return data.ends_with(b"\r\n").then_some(()).ok_or("Bad line");
            }
            if b == 0 {
                return Err("Bad header");
            }
        }
        Err("Missing line")
    }
    fn body(
        &mut self,
        mut left: Option<u64>,
        send: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        while left != Some(0) && self.available()? {
            let n = left.unwrap_or(u64::MAX).min((self.end - self.pos) as u64) as usize;
            send(&(n as u32).to_le_bytes())?;
            send(&self.data[self.pos..self.pos + n])?;
            self.pos += n;
            if let Some(count) = &mut left {
                *count -= n as u64;
            }
        }
        if left.unwrap_or(0) != 0 {
            return Err("Short body");
        }
        Ok(())
    }
}

pub fn forward(
    recv: &mut dyn FnMut(&mut [u8]) -> i32,
    head: bool,
    send: &mut dyn FnMut(&[u8]) -> Result<()>,
    started: &mut bool,
) -> Result<bool> {
    let mut input = Input {
        recv,
        data: [0; 8192],
        pos: 0,
        end: 0,
    };
    let mut raw = Vec::new();
    for _ in 0..8 {
        raw.clear();
        while !raw.ends_with(b"\r\n\r\n") {
            input.line(&mut raw)?;
        }
        let mut lines = raw.split(|b| *b == b'\n');
        let mut first = core::str::from_utf8(lines.next().ok_or("No status")?)
            .map_err(|_| "Bad status")?
            .split_ascii_whitespace();
        let mut keep = match first.next() {
            Some("HTTP/1.1") => true,
            Some("HTTP/1.0") => false,
            _ => return Err("Bad protocol"),
        };
        let status = first
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|n| (100..=599).contains(n))
            .ok_or("Bad status")?;
        if status == 101 {
            return Err("Upgrade unsupported");
        }
        if status < 200 {
            continue;
        }
        let mut length = None;
        let mut chunks = false;
        for line in lines {
            if line == b"\r" {
                break;
            }
            let i = line.iter().position(|b| *b == b':').ok_or("Bad header")?;
            let key = &line[..i];
            if key.is_empty() || key.iter().any(|b| *b <= 32 || *b >= 127) {
                return Err("Bad field name");
            }
            if key.eq_ignore_ascii_case(b"content-length") {
                let n = core::str::from_utf8(&line[i + 1..])
                    .map_err(|_| "Length")?
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| "Length")?;
                if length.replace(n).is_some() {
                    return Err("Duplicate length");
                }
            } else if key.eq_ignore_ascii_case(b"transfer-encoding") {
                if chunks || !line[i + 1..].trim_ascii().eq_ignore_ascii_case(b"chunked") {
                    return Err("Unsupported transfer encoding");
                }
                chunks = true;
            } else if key.eq_ignore_ascii_case(b"connection") {
                let close = |word: &[u8]| word.trim_ascii().eq_ignore_ascii_case(b"close");
                keep &= !line[i + 1..].split(|b| *b == b',').any(close);
            }
        }
        if chunks && length.is_some() {
            return Err("Conflicting framing");
        }
        *started = true;
        send(&0u32.to_le_bytes())?;
        send(&status.to_le_bytes())?;
        send(&(raw.len() as u32).to_le_bytes())?;
        send(&raw)?;
        if !head && !matches!(status, 204 | 304) {
            if chunks {
                loop {
                    raw.clear();
                    input.line(&mut raw)?;
                    let line = core::str::from_utf8(&raw).map_err(|_| "Chunk")?;
                    let field = line.split(';').next().unwrap_or("").trim();
                    let n = u64::from_str_radix(field, 16).map_err(|_| "Chunk length")?;
                    if n == 0 {
                        raw.clear();
                        loop {
                            let old = raw.len();
                            input.line(&mut raw)?;
                            if raw.len() == old + 2 {
                                break;
                            }
                        }
                        break;
                    }
                    input.body(Some(n), send)?;
                    raw.clear();
                    input.line(&mut raw)?;
                    if raw != b"\r\n" {
                        return Err("Chunk end");
                    }
                }
            } else {
                // Without a length the end of the connection ends the body.
                keep &= length.is_some();
                input.body(length, send)?;
            }
        }
        keep &= input.pos == input.end;
        send(&(if keep { KEPT } else { 0 }).to_le_bytes())?;
        return Ok(keep);
    }
    Err("Too many informational responses")
}

/// Whether this way to sign in belongs to a connection: NTLM and Negotiate.
pub fn for_connection(authorization: &str) -> bool {
    let scheme = authorization.trim_start().split([' ', '\t']).next().unwrap_or("");
    ["ntlm", "negotiate"].iter().any(|s| s.eq_ignore_ascii_case(scheme))
}
