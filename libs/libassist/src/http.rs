//! Answers of the relay over HTTP/1.1, as bytes come in.

use alloc::{string::String, vec::Vec};

/// Longest header and longest line in front of a chunk.
const HEAD: usize = 32 << 10;

#[derive(Default)]
enum State {
    #[default]
    Head,
    /// Until the connection ends.
    Rest,
    Length(usize),
    Size,
    Chunk(usize),
    /// The empty line behind a chunk.
    Gap,
    Done,
}

#[derive(Default)]
pub struct Response {
    pub status: u16,
    state: State,
    held: Vec<u8>,
}

impl Response {
    /// Gives the bytes of the body. None if this is no such answer.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        self.held.extend(bytes);
        let mut out = Vec::new();
        loop {
            match self.state {
                State::Head => {
                    let Some(head) = self.until(b"\r\n\r\n")? else { break };
                    self.state = self.head(&String::from_utf8_lossy(&head))?;
                }
                State::Rest => {
                    out.append(&mut self.held);
                    break;
                }
                State::Length(left) | State::Chunk(left) => {
                    let n = left.min(self.held.len());
                    out.extend(self.held.drain(..n));
                    let chunk = matches!(self.state, State::Chunk(_));
                    self.state = match (chunk, left - n) {
                        (true, 0) => State::Gap,
                        (false, 0) => State::Done,
                        (true, left) => State::Chunk(left),
                        (false, left) => State::Length(left),
                    };
                    if left > n {
                        break;
                    }
                }
                State::Size => {
                    let Some(line) = self.until(b"\r\n")? else { break };
                    let line = String::from_utf8(line).ok()?;
                    let size = usize::from_str_radix(line.split(';').next()?.trim(), 16).ok()?;
                    self.state = if size == 0 { State::Done } else { State::Chunk(size) };
                }
                State::Gap => {
                    let Some(gap) = self.until(b"\r\n")? else { break };
                    if !gap.is_empty() {
                        return None;
                    }
                    self.state = State::Size;
                }
                State::Done => break,
            }
        }
        Some(out)
    }

    /// Nothing more comes.
    pub fn done(&self) -> bool {
        matches!(self.state, State::Done)
    }

    fn until(&mut self, end: &[u8]) -> Option<Option<Vec<u8>>> {
        let Some(at) = self.held.windows(end.len()).position(|w| w == end) else {
            return (self.held.len() <= HEAD).then_some(None);
        };
        let mut part: Vec<u8> = self.held.drain(..at + end.len()).collect();
        part.truncate(at);
        Some(Some(part))
    }

    fn head(&mut self, head: &str) -> Option<State> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        first.next().filter(|v| v.starts_with("HTTP/1."))?;
        self.status = first.next()?.parse().ok()?;
        let mut state = if matches!(self.status, 204 | 304) { State::Done } else { State::Rest };
        for line in lines {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("transfer-encoding") && value.trim().eq_ignore_ascii_case("chunked") {
                return Some(State::Size);
            }
            if name.eq_ignore_ascii_case("content-length") && matches!(state, State::Rest) {
                state = State::Length(value.trim().parse().ok()?);
            }
        }
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole, and byte by byte.
    fn read(text: &str) -> Option<(u16, Vec<u8>, bool)> {
        let (mut a, mut b) = (Response::default(), Response::default());
        let whole = a.feed(text.as_bytes())?;
        let mut parts = Vec::new();
        for byte in text.bytes() {
            parts.extend(b.feed(&[byte])?);
        }
        assert_eq!((&whole, a.status, a.done()), (&parts, b.status, b.done()));
        Some((a.status, whole, a.done()))
    }

    #[test]
    fn answers() {
        assert_eq!(read("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhix"), Some((200, b"hi".to_vec(), true)));
        assert_eq!(read("HTTP/1.1 204 No\r\n\r\n"), Some((204, vec![], true)));
        assert_eq!(read("HTTP/1.1 200 OK\r\n\r\nstream"), Some((200, b"stream".to_vec(), false)));
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;x=y\r\nhello\r\n2\r\n!!\r\n0\r\n\r\n";
        assert_eq!(read(chunked), Some((200, b"hello!!".to_vec(), true)));
        assert_eq!(read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n"), None);
        assert_eq!(read("SSH-2.0\r\n\r\n"), None);
    }
}
