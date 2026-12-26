//! The clipboard, as the agent of SPICE in the guest speaks about it (`vd_agent.h`
//! of the SPICE protocol). Both sides only say that there is new text, and send
//! it when the other one asks. Everything that arrives comes from the guest.
use alloc::{string::String, vec::Vec};

/// Longest text in bytes
const LIMIT: usize = libavm::CLIPBOARD_LIMIT;
/// Bytes that the agent takes at once
const CHUNK: usize = 2048;
/// Port of the client in the header of each chunk
const CLIENT: u32 = 1;
const PROTOCOL: u32 = 1;
const HEADER: usize = 20;

const CLIPBOARD: u32 = 4;
const CAPABILITIES: u32 = 6;
const GRAB: u32 = 7;
const REQUEST: u32 = 8;

const NOTHING: u32 = 0;
const TEXT: u32 = 1;

const BY_DEMAND: u32 = 1 << 5;
/// Messages name one of several clipboards. 0 is the one people know.
const SELECTION: u32 = 1 << 6;
const LINES_CRLF: u32 = 1 << 9;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Agent {
    /// Head of the current chunk and what is left of it
    head: Vec<u8>,
    left: usize,
    client: bool,
    message: Vec<u8>,
    /// Bytes of a message that nobody wants
    skip: usize,
    able: u32,
    /// Text of this computer that the guest may ask for
    offered: Option<String>,
    asked: bool,
    received: Option<String>,
    /// For the guest
    pub output: Vec<u8>,
}

impl Agent {
    /// A program in the guest listens now, or no longer. It learns what was
    /// offered before it was there.
    pub fn restart(&mut self, open: bool) {
        *self = Self { offered: self.offered.take(), ..Self::default() };
        if open {
            self.announce(true);
        }
    }

    pub fn offer(&mut self, text: String) {
        if text.len() <= LIMIT {
            self.offered = Some(text);
            self.grab();
        }
    }

    /// Text that was copied in the guest
    pub fn take(&mut self) -> Option<String> {
        self.received.take()
    }

    pub fn feed(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            if self.left == 0 {
                let count = (8 - self.head.len()).min(data.len());
                self.head.extend_from_slice(&data[..count]);
                data = &data[count..];
                if self.head.len() == 8 {
                    self.client = word(&self.head, 0) == Some(CLIENT);
                    self.left = word(&self.head, 4).unwrap_or(0) as usize;
                    self.head.clear();
                }
                continue;
            }
            let (part, rest) = data.split_at(self.left.min(data.len()));
            self.left -= part.len();
            data = rest;
            if self.client {
                self.collect(part);
            }
        }
    }

    fn collect(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            if self.skip != 0 {
                let count = self.skip.min(data.len());
                self.skip -= count;
                data = &data[count..];
                continue;
            }
            let size = match word(&self.message, 16) {
                Some(size) => size as usize,
                None => 0,
            };
            let count = (HEADER + size - self.message.len()).min(data.len());
            self.message.extend_from_slice(&data[..count]);
            data = &data[count..];
            let Some(size) = word(&self.message, 16) else { continue };
            let size = size as usize;
            if size > LIMIT + 8 || word(&self.message, 0) != Some(PROTOCOL) {
                self.message.clear();
                self.skip = size;
            } else if self.message.len() == HEADER + size {
                let message = core::mem::take(&mut self.message);
                self.handle(word(&message, 4).unwrap_or(0), &message[HEADER..]);
            }
        }
    }

    fn handle(&mut self, kind: u32, body: &[u8]) {
        if kind == CAPABILITIES {
            self.able = word(body, 4).unwrap_or(0);
            if word(body, 0).unwrap_or(0) != 0 {
                self.announce(false);
            }
            return self.grab();
        }
        if self.able & SELECTION == 0 || body.first() != Some(&0) || body.len() < 4 {
            return;
        }
        let body = &body[4..];
        match kind {
            GRAB => {
                self.offered = None;
                self.asked = body.chunks_exact(4).any(|kind| word(kind, 0) == Some(TEXT));
                if self.asked {
                    self.send(REQUEST, &[0, TEXT], &[]);
                }
            }
            REQUEST => match self.offered.take() {
                Some(text) if word(body, 0) == Some(TEXT) => {
                    let data = if self.able & LINES_CRLF != 0 { text.replace('\n', "\r\n") } else { text.clone() };
                    self.offered = Some(text);
                    self.send(CLIPBOARD, &[0, TEXT], data.as_bytes());
                }
                text => {
                    self.offered = text;
                    self.send(CLIPBOARD, &[0, NOTHING], &[]);
                }
            },
            CLIPBOARD if core::mem::take(&mut self.asked) && word(body, 0) == Some(TEXT) => {
                // Other control characters could give orders to a terminal.
                let text = String::from_utf8_lossy(&body[4..]);
                let text = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>();
                if !text.is_empty() && text.len() <= LIMIT {
                    self.received = Some(text);
                }
            }
            _ => {}
        }
    }

    fn announce(&mut self, request: bool) {
        self.send(CAPABILITIES, &[request as u32, BY_DEMAND | SELECTION], &[]);
    }

    fn grab(&mut self) {
        if self.offered.is_some() && self.able & (BY_DEMAND | SELECTION) == BY_DEMAND | SELECTION {
            self.asked = false;
            self.send(GRAB, &[0, TEXT], &[]);
        }
    }

    fn send(&mut self, kind: u32, words: &[u32], data: &[u8]) {
        let size = words.len() * 4 + data.len();
        let mut message = Vec::with_capacity(HEADER + size);
        for value in [PROTOCOL, kind, 0, 0, size as u32].iter().chain(words) {
            message.extend_from_slice(&value.to_le_bytes());
        }
        message.extend_from_slice(data);
        for chunk in message.chunks(CHUNK) {
            self.output.extend_from_slice(&CLIENT.to_le_bytes());
            self.output.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            self.output.extend_from_slice(chunk);
        }
    }
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Two agents of this kind can talk to each other.
    fn pass(from: &mut Agent, to: &mut Agent, step: usize) {
        let sent = core::mem::take(&mut from.output);
        sent.chunks(step).for_each(|part| to.feed(part));
    }

    fn talk(a: &mut Agent, b: &mut Agent, step: usize) {
        for _ in 0..6 {
            pass(a, b, step);
            pass(b, a, step);
        }
        assert!(a.output.is_empty() && b.output.is_empty());
    }

    #[test]
    fn text_goes_both_ways_in_any_pieces() {
        for step in [1, 7, 2048, 1 << 20] {
            let (mut a, mut b) = (Agent::default(), Agent::default());
            a.offer("before the start".into());
            a.restart(true);
            talk(&mut a, &mut b, step);
            assert_eq!(b.take().as_deref(), Some("before the start"));
            let long = "Grüße\n".repeat(2000);
            b.offer(long.clone());
            talk(&mut a, &mut b, step);
            assert_eq!((a.take(), b.take()), (Some(long), None));
            // The guest owns the clipboard now.
            assert_eq!(a.offered, None);
        }
    }

    #[test]
    fn text_from_the_guest_cannot_give_orders() {
        let (mut a, mut b) = (Agent::default(), Agent::default());
        a.restart(true);
        talk(&mut a, &mut b, 9);
        b.offer("a\u{1b}[31m\r\nb\0\tc".into());
        talk(&mut a, &mut b, 9);
        assert_eq!(a.take().as_deref(), Some("a[31m\nb\tc"));
        // Text that nobody asked for
        b.send(CLIPBOARD, &[0, TEXT], b"push");
        talk(&mut a, &mut b, 9);
        assert_eq!(a.take(), None);
    }

    #[test]
    fn windows_gets_its_line_ends() {
        let mut a = Agent { able: BY_DEMAND | SELECTION | LINES_CRLF, ..Agent::default() };
        a.offer("1\n2".into());
        a.output.clear();
        a.handle(REQUEST, &[0, 0, 0, 0, 1, 0, 0, 0]);
        assert!(a.output.ends_with(b"1\r\n2"));
    }

    #[test]
    fn broken_messages_stay_harmless() {
        let mut state = 1u32;
        let mut random = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            state >> 8
        };
        let mut a = Agent { able: BY_DEMAND | SELECTION, ..Agent::default() };
        for _ in 0..50_000 {
            let mut data = vec![];
            for value in [1, 20 + random() % 40, 1, random() % 12, 0, 0, random() % 30, random() % 2, random() % 3] {
                data.extend_from_slice(&value.to_le_bytes());
            }
            data.truncate(random() as usize % 37);
            a.feed(&data);
            a.output.clear();
            assert!(a.message.len() <= HEADER + LIMIT + 8);
        }
        // A size that no memory could hold
        let mut a = Agent::default();
        let mut data = vec![];
        for value in [1, u32::MAX, 1, CLIPBOARD, 0, 0, u32::MAX - 20] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        a.feed(&data);
        a.feed(&vec![1; 1 << 20]);
        assert!(a.message.capacity() < 1 << 10);
    }
}
