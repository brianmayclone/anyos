//! Reads what a server answers (RFC 9112).
use alloc::{string::String, vec::Vec};

/// Servers that send more than this in front of the content are not serious.
pub const MAX_HEAD: usize = 300 * 1024;

pub struct Head {
    /// As it was sent, with the empty line at the end.
    pub text: String,
    pub version: String,
    pub status: u16,
}

/// Where the content begins, once the whole head is there.
pub fn head_end(data: &[u8]) -> Option<usize> {
    let mut line = 0;
    for (i, &byte) in data.iter().enumerate() {
        if byte != b'\n' {
            continue;
        }
        if matches!(&data[line..i], b"" | b"\r") && line != 0 {
            return Some(i + 1);
        }
        line = i + 1;
    }
    None
}

impl Head {
    pub fn parse(data: &[u8]) -> Option<Head> {
        let text = String::from_utf8_lossy(data).into_owned();
        let mut words = text.lines().next()?.split_ascii_whitespace();
        let version = words.next()?.strip_prefix("HTTP/")?.into();
        let status = words.next().filter(|s| s.len() == 3)?.parse().ok()?;
        Some(Head { text, version, status })
    }

    pub fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.text.lines().skip(1).filter_map(move |line| {
            let (key, value) = line.split_once(':')?;
            key.trim_end().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    pub fn value<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        self.values(name).next()
    }

    /// Where the server wants us to go.
    pub fn redirect(&self) -> Option<&str> {
        matches!(self.status, 301 | 302 | 303 | 307 | 308).then(|| self.value("location"))?
    }

    /// How the end of the content is found. `None` if the head contradicts
    /// itself, as somebody could hide a second answer that way.
    pub fn body(&self, method: &str) -> Option<Body> {
        if method == "HEAD" || self.status < 200 || matches!(self.status, 204 | 304) {
            return Some(Body::Length(0));
        }
        if let Some(coding) = self.values("transfer-encoding").last() {
            let last = coding.rsplit(',').next().unwrap_or("").trim();
            return Some(if last.eq_ignore_ascii_case("chunked") { Body::Chunks(Chunk::Size(None)) } else { Body::Open });
        }
        let mut length = None;
        for value in self.values("content-length").flat_map(|v| v.split(',')) {
            let value = value.trim();
            let number: u64 = value.parse().ok().filter(|_| value.bytes().all(|c| c.is_ascii_digit()))?;
            if length.is_some_and(|known| known != number) {
                return None;
            }
            length = Some(number);
        }
        Some(length.map_or(Body::Open, Body::Length))
    }
}

pub enum Body {
    /// This much is still to come.
    Length(u64),
    Chunks(Chunk),
    /// It ends with the connection.
    Open,
}

pub enum Chunk {
    /// Digits so far.
    Size(Option<u64>),
    /// The rest of the line behind the digits.
    Rest(u64),
    Data(u64),
    /// The line break behind the data.
    Break,
    /// Lines behind the last chunk. Whether this one is empty so far.
    Trailer(bool),
    End,
}

impl Body {
    pub fn done(&self) -> bool {
        matches!(self, Body::Length(0) | Body::Chunks(Chunk::End))
    }

    /// Whether the connection may end here.
    pub fn may_end(&self) -> bool {
        self.done() || matches!(self, Body::Open)
    }

    /// Adds the content in `data` to `out`. `None` if it is damaged.
    pub fn feed(&mut self, mut data: &[u8], out: &mut Vec<u8>) -> Option<()> {
        match self {
            Body::Open => out.extend_from_slice(data),
            Body::Length(left) => {
                let n = (*left).min(data.len() as u64);
                out.extend_from_slice(&data[..n as usize]);
                *left -= n;
            }
            Body::Chunks(state) => {
                while let Some(&byte) = data.first() {
                    if let Chunk::Data(left) = state {
                        let n = (*left).min(data.len() as u64);
                        out.extend_from_slice(&data[..n as usize]);
                        data = &data[n as usize..];
                        *left -= n;
                        if *left == 0 {
                            *state = Chunk::Break;
                        }
                        continue;
                    }
                    data = &data[1..];
                    let begin = |size| if size == 0 { Chunk::Trailer(true) } else { Chunk::Data(size) };
                    *state = match (&state, byte) {
                        (Chunk::End, _) => return Some(()),
                        (Chunk::Size(size), _) if byte.is_ascii_hexdigit() => {
                            let digit = (byte as char).to_digit(16)? as u64;
                            Chunk::Size(Some(size.unwrap_or(0).checked_mul(16)?.checked_add(digit)?))
                        }
                        (Chunk::Size(size), b'\n') => begin((*size)?),
                        (Chunk::Size(size), b'\r' | b';' | b' ' | b'\t') => Chunk::Rest((*size)?),
                        (Chunk::Size(_), _) => return None,
                        (Chunk::Rest(size), b'\n') => begin(*size),
                        (Chunk::Rest(size), _) => Chunk::Rest(*size),
                        (Chunk::Break, b'\r') => Chunk::Break,
                        (Chunk::Break, b'\n') => Chunk::Size(None),
                        (Chunk::Break, _) => return None,
                        (Chunk::Trailer(true), b'\n') => Chunk::End,
                        (Chunk::Trailer(empty), b'\r') => Chunk::Trailer(*empty),
                        (Chunk::Trailer(_), b'\n') => Chunk::Trailer(true),
                        (Chunk::Trailer(_), _) => Chunk::Trailer(false),
                        (Chunk::Data(_), _) => return None,
                    };
                }
            }
        }
        Some(())
    }
}
