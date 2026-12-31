// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Writing XML.

use alloc::{string::String, vec::Vec};

/// Writes elements one after the other. What cannot be in XML, such as most
/// control characters, is left out.
pub struct Writer {
    out: String,
    /// Where the names of the open elements are in `out`
    open: Vec<(usize, usize)>,
    in_tag: bool,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Writer {
    pub fn new() -> Writer {
        let out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        Writer { out, open: Vec::new(), in_tag: false }
    }

    /// Without the line that begins a file.
    pub(super) fn fragment() -> Writer {
        Writer { out: String::new(), open: Vec::new(), in_tag: false }
    }

    /// What was written, with the last tag still open.
    pub(super) fn into_open_tag(self) -> String {
        self.out
    }

    fn close_tag(&mut self) {
        if core::mem::take(&mut self.in_tag) {
            self.out.push('>');
        }
    }

    pub fn start(&mut self, name: &str) {
        self.close_tag();
        self.out.push('<');
        self.open.push((self.out.len(), name.len()));
        self.out.push_str(name);
        self.in_tag = true;
    }

    /// Adds an attribute to the element that was just started.
    pub fn attr(&mut self, name: &str, value: &str) {
        debug_assert!(self.in_tag, "attributes come before the content");
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push_str("=\"");
        escape(&mut self.out, value, true);
        self.out.push('"');
    }

    pub fn text(&mut self, text: &str) {
        self.close_tag();
        escape(&mut self.out, text, false);
    }

    /// Puts in finished XML, such as from [`super::Reader::capture`].
    pub fn raw(&mut self, xml: &str) {
        self.close_tag();
        self.out.push_str(xml);
    }

    pub fn end(&mut self) {
        let Some((at, len)) = self.open.pop() else { return };
        if core::mem::take(&mut self.in_tag) {
            self.out.push_str("/>");
        } else {
            self.out.push_str("</");
            let name = String::from(&self.out[at..at + len]);
            self.out.push_str(&name);
            self.out.push('>');
        }
    }

    /// An element with attributes and no content.
    pub fn empty(&mut self, name: &str, attrs: &[(&str, &str)]) {
        self.start(name);
        for (name, value) in attrs {
            self.attr(name, value);
        }
        self.end();
    }

    /// Ends all open elements and returns the file.
    pub fn finish(mut self) -> Vec<u8> {
        while !self.open.is_empty() {
            self.end();
        }
        self.out.into_bytes()
    }
}

fn escape(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\n' if attribute => out.push_str("&#10;"),
            // A reader would make a line feed of it.
            '\r' => out.push_str("&#13;"),
            _ if super::read::is_allowed(c) => out.push(c),
            _ => {}
        }
    }
}
