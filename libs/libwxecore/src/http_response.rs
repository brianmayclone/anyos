//! Bounded HTTP/1.x framing for a single WinHTTP request. A normal
//! response is a header record, length-prefixed body segments and zero.
//! The caller can distinguish a failed or truncated body from clean EOF.
use alloc::vec::Vec;
type Result<T> = core::result::Result<T, &'static str>;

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
            if n == libhttps::TIMED_OUT {
                return Err("Timeout");
            }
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
) -> Result<()> {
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
        if !matches!(first.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
            return Err("Bad protocol");
        }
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
                input.body(length, send)?;
            }
        }
        return send(&0u32.to_le_bytes());
    }
    Err("Too many informational responses")
}
