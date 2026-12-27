//! One end of a connection through the relay, without the network: texts from
//! the relay go in, calls for the relay come out.

use alloc::{format, string::String, vec::Vec};

use libnoise::Key;

use crate::{
    link::{Link, Lost},
    pairing::{Paired, Place},
    relay::{Inbox, Outbox},
};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Call {
    pub method: &'static str,
    pub path: String,
    /// JSON.
    pub body: String,
}

pub fn put(path: String, text: &str) -> Call {
    Call { method: "PUT", path, body: format!("\"{text}\"") }
}
pub fn delete(path: String) -> Call {
    Call { method: "DELETE", path, body: String::new() }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut out = [0; N];
    if text.len() != 2 * N || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    for (byte, pair) in out.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(core::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}
/// Where the visit takes place.
pub fn place(place: &Place) -> String {
    format!("links/{}", hex(place))
}
/// The name of one try or connection.
pub fn valid_run(run: &str) -> bool {
    run.len() == 32 && run.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub struct End {
    out: String,
    into: String,
    outbox: Outbox,
    inbox: Inbox,
    link: Link,
    calls: Vec<Call>,
}

impl End {
    /// `desk` is true on the developer's side. The tester's side makes up a
    /// new `run` for every connection, and both need a new `once`.
    pub fn new(desk: bool, run: &str, own: Key, once: Key, paired: &Paired) -> Self {
        let path = |up: bool| format!("{}/{}/{run}", place(&paired.place), if up { "up" } else { "down" });
        let link = Link::new(!desk, own, once, paired.theirs);
        Self { out: path(!desk), into: path(desk), outbox: Outbox::default(), inbox: Inbox::default(), link, calls: Vec::new() }
    }

    /// The path to listen to.
    pub fn listens(&self) -> &str {
        &self.into
    }
    pub fn ready(&self) -> bool {
        self.link.ready()
    }

    /// What has to be done at the relay now, in this order.
    pub fn calls(&mut self) -> Vec<Call> {
        let bytes = self.link.take();
        for (name, text) in self.outbox.pieces(&bytes) {
            self.calls.push(put(format!("{}/{name}", self.out), &text));
        }
        core::mem::take(&mut self.calls)
    }

    pub fn send(&mut self, message: &[u8]) -> Result<(), Lost> {
        self.link.send(message)
    }

    /// A piece with its name. Complete messages come out.
    pub fn take(&mut self, name: &str, text: &str) -> Result<Vec<Vec<u8>>, Lost> {
        let bytes = self.inbox.take(name, text).ok_or(Lost::Broken)?;
        self.calls.push(delete(format!("{}/{name}", self.into)));
        self.link.receive(&bytes)
    }
}
