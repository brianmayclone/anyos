//! How bytes pass through the relay, a Firebase Realtime Database over its
//! REST interface: one side puts numbered pieces below a path, the other one
//! listens there, takes them in their order and deletes them.
//!
//! ```text
//! pair/4827/run                  the desk opens a ticket
//! pair/4827/up|down/RUN/PIECE    pairing, RUN is one try
//! pair/4827/grant/RUN            the number was right
//! links/PLACE/up|down/RUN/PIECE  the visit, RUN is one connection
//! ```

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

/// Bytes of a piece, before they become text.
pub const PIECE: usize = 128 << 10;
/// Pieces that may wait for one that is missing.
const AHEAD: u32 = 64;

/// The names must not look like the indexes of a list, or the database makes
/// one out of them.
pub fn piece(number: u32) -> String {
    format!("p{number:08}")
}
fn number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix('p').filter(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()))?;
    digits.parse().ok()
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 for addresses, without padding. It needs no escapes in JSON.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let all = part.iter().enumerate().fold(0u32, |all, (i, &b)| all | (b as u32) << (16 - 8 * i));
        (0..=part.len()).for_each(|i| out.push(DIGITS[(all >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for part in text.as_bytes().chunks(4) {
        let mut all = 0u32;
        for (i, c) in part.iter().enumerate() {
            let value = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'-' => 62,
                b'_' => 63,
                _ => return None,
            };
            all |= (value as u32) << (18 - 6 * i);
        }
        let bytes = part.len() - 1;
        // One digit is no byte, and unused bits are zero.
        if bytes == 0 || all & (0xff_ffff >> (8 * bytes)) != 0 {
            return None;
        }
        out.extend(&all.to_be_bytes()[1..1 + bytes]);
    }
    Some(out)
}

/// Splits what goes out into pieces with their names.
#[derive(Default)]
pub struct Outbox(u32);

impl Outbox {
    pub fn pieces(&mut self, bytes: &[u8]) -> Vec<(String, String)> {
        let name = |part: &[u8]| {
            self.0 += 1;
            (piece(self.0), encode(part))
        };
        bytes.chunks(PIECE).map(name).collect()
    }
}

/// Puts what comes in back into its order. After an interruption the relay
/// shows everything again that was not deleted yet.
#[derive(Default)]
pub struct Inbox {
    last: u32,
    ahead: BTreeMap<u32, Vec<u8>>,
}

impl Inbox {
    /// Bytes that are complete now. None if this makes no sense.
    pub fn take(&mut self, name: &str, text: &str) -> Option<Vec<u8>> {
        let n = number(name)?;
        let mut out = Vec::new();
        if n <= self.last {
            return Some(out);
        }
        if n - self.last > AHEAD || text.len() > PIECE.div_ceil(3) * 4 {
            return None;
        }
        self.ahead.entry(n).or_insert(decode(text)?);
        while let Some(bytes) = self.ahead.remove(&(self.last + 1)) {
            self.last += 1;
            out.extend(bytes);
        }
        Some(out)
    }
}

/// What the relay reports while somebody listens.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    /// Texts with their paths below the place that is listened to. A text that
    /// was deleted is left out.
    Texts(Vec<(String, String)>),
    Alive,
    /// The relay does not allow it any more.
    Over,
}

/// Longest event: the pieces that wait, in one answer.
const EVENT: usize = 16 << 20;

/// Server-sent events, as bytes come in.
#[derive(Default)]
pub struct Events {
    line: Vec<u8>,
    name: String,
    data: String,
}

impl Events {
    pub fn feed(&mut self, bytes: &[u8]) -> Option<Vec<Event>> {
        let mut out = Vec::new();
        for part in bytes.split_inclusive(|&b| b == b'\n') {
            if self.line.len() + self.data.len() + part.len() > EVENT {
                return None;
            }
            self.line.extend(part);
            if self.line.last() != Some(&b'\n') {
                break;
            }
            let line = core::mem::take(&mut self.line);
            let line = core::str::from_utf8(&line).ok()?.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                let (name, data) = (core::mem::take(&mut self.name), core::mem::take(&mut self.data));
                match name.as_str() {
                    "put" | "patch" => out.push(Event::Texts(texts(&data)?)),
                    "keep-alive" => out.push(Event::Alive),
                    "cancel" | "auth_revoked" => out.push(Event::Over),
                    _ => {}
                }
            } else if let Some(name) = line.strip_prefix("event:") {
                self.name = name.trim().into();
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.trim_start());
            }
        }
        Some(out)
    }
}

/// `{"path": "/a", "data": VALUE}`
fn texts(data: &str) -> Option<Vec<(String, String)>> {
    let mut all = Vec::new();
    let mut json = Json(data.as_bytes());
    json.value("", 0, &mut all)?;
    if !json.rest().is_empty() {
        return None;
    }
    let base = all.iter().find(|(p, _)| p == "/path").map(|(_, t)| String::from(t.trim_end_matches('/')))?;
    let below = |(path, text): (String, String)| Some((format!("{base}{}", path.strip_prefix("/data")?), text));
    Some(all.into_iter().filter_map(below).collect())
}

/// Only what the relay sends: objects and texts. Numbers and the like are
/// skipped.
struct Json<'a>(&'a [u8]);
impl Json<'_> {
    fn rest(&mut self) -> &[u8] {
        self.0 = self.0.trim_ascii_start();
        self.0
    }
    fn eat(&mut self, c: u8) -> bool {
        let found = self.rest().first() == Some(&c);
        self.0 = &self.0[found as usize..];
        found
    }
    fn text(&mut self) -> Option<String> {
        if !self.eat(b'"') {
            return None;
        }
        let end = self.0.iter().position(|&b| b == b'"')?;
        let (text, rest) = (&self.0[..end], &self.0[end + 1..]);
        self.0 = rest;
        // Neither names nor base64 have any escapes.
        if text.contains(&b'\\') { None } else { core::str::from_utf8(text).ok().map(String::from) }
    }
    fn value(&mut self, path: &str, depth: u8, out: &mut Vec<(String, String)>) -> Option<()> {
        match *self.rest().first()? {
            b'"' => out.push((path.into(), self.text()?)),
            b'{' if depth < 8 => {
                self.eat(b'{');
                if self.eat(b'}') {
                    return Some(());
                }
                loop {
                    let name = self.text()?;
                    // In a patch the names can be paths.
                    let below = format!("{path}/{}", name.trim_start_matches('/'));
                    if !self.eat(b':') {
                        return None;
                    }
                    self.value(&below, depth + 1, out)?;
                    if self.eat(b'}') {
                        break;
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'{' | b'[' => return None,
            _ => {
                let end = self.0.iter().position(|b| matches!(b, b',' | b'}')).unwrap_or(self.0.len());
                self.0 = &self.0[end..];
            }
        }
        Some(())
    }
}
