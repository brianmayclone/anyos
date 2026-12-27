//! Fetches what a Linux program has copied, step by step: first the list of
//! formats, then the text, then the same text with its formatting.
//! The program can be slow, hang, end halfway or send too much. Nothing here
//! waits. No dependencies, for tests on the host.
use alloc::vec::Vec;

/// The clipboard of anyOS holds this much text.
pub const TEXT_BYTES: usize = 64 * 1024;
pub const HTML_BYTES: usize = 1024 * 1024;
/// A program that says nothing for this long does not answer any more.
const SILENCE_MS: u32 = 2000;
/// Many small parts must not go on forever either.
const TOTAL_MS: u32 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The list of formats.
    List,
    Text,
    Html,
}

/// What the program offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub text: bool,
    pub html: bool,
    /// Password managers mark what must not be kept.
    pub secret: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub text: Vec<u8>,
    pub html: Vec<u8>,
    pub secret: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Ask the program for this format.
    Ask(Format),
    Wait,
    /// Over. None if there is nothing to take.
    Done(Option<Content>),
}

pub struct Transfer {
    format: Format,
    offer: Offer,
    content: Content,
    part: Vec<u8>,
    in_parts: bool,
    started: u32,
    heard: u32,
}

impl Transfer {
    /// Ask for `Format::List` right after this.
    pub fn new(now: u32) -> Self {
        Self {
            format: Format::List,
            offer: Offer::default(),
            content: Content::default(),
            part: Vec::new(),
            in_parts: false,
            started: now,
            heard: now,
        }
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn in_parts(&self) -> bool {
        self.in_parts
    }

    pub fn offered(&mut self, offer: Offer, now: u32) -> Next {
        if self.format != Format::List {
            return Next::Wait;
        }
        self.offer = offer;
        self.content.secret = offer.secret;
        // The clipboard of anyOS has no formatting without a text.
        if offer.text { self.ask(Format::Text, now) } else { Next::Done(None) }
    }

    /// The program announces its content in parts.
    pub fn parts_follow(&mut self, now: u32) {
        self.in_parts = self.format != Format::List;
        self.heard = now;
    }

    /// The whole content, or one part of it. An empty part is the end.
    pub fn received(&mut self, bytes: &[u8], now: u32) -> Next {
        let limit = match self.format {
            Format::List => return Next::Wait,
            Format::Text => TEXT_BYTES,
            Format::Html => HTML_BYTES,
        };
        self.heard = now;
        if self.part.len() + bytes.len() > limit {
            return self.failed(now);
        }
        self.part.extend_from_slice(bytes);
        if self.in_parts && !bytes.is_empty() {
            return Next::Wait;
        }
        self.in_parts = false;
        let whole = core::mem::take(&mut self.part);
        if self.format == Format::Html {
            self.content.html = whole;
            return self.finish();
        }
        if whole.is_empty() {
            return Next::Done(None);
        }
        self.content.text = whole;
        if self.offer.html { self.ask(Format::Html, now) } else { self.finish() }
    }

    /// The program refused, ended, or sent too much. Half a text is worse
    /// than none, but a text without its formatting is fine.
    pub fn failed(&mut self, _now: u32) -> Next {
        self.part = Vec::new();
        if self.format == Format::Html { self.finish() } else { Next::Done(None) }
    }

    /// Call it regularly.
    pub fn tick(&mut self, now: u32) -> Next {
        if now.wrapping_sub(self.heard) >= SILENCE_MS || now.wrapping_sub(self.started) >= TOTAL_MS {
            return self.failed(now);
        }
        Next::Wait
    }

    fn ask(&mut self, format: Format, now: u32) -> Next {
        self.format = format;
        self.heard = now;
        Next::Ask(format)
    }

    fn finish(&mut self) -> Next {
        Next::Done(Some(core::mem::take(&mut self.content)))
    }
}
