// SPDX-License-Identifier: MIT
//! A private page occupies a position between visits without storing its URL.
use crate::places::Places;
use alloc::{string::String, vec::Vec};

#[derive(Default)]
pub(crate) struct History {
    entries: Vec<String>,
    // Either the selected entry or the insertion point before the next visit.
    index: usize,
    between: bool,
    // Back or Forward requested a document that may still fail to load.
    traversal: Option<usize>,
}

impl History {
    pub fn current(&self) -> Option<usize> {
        (!self.between && self.index < self.entries.len()).then_some(self.index)
    }

    pub fn url(&self) -> Option<&str> {
        self.current().map(|pos| self.entries[pos].as_str())
    }

    pub fn destination(&self, offset: isize) -> Option<(usize, &str)> {
        if offset == 0 {
            return None;
        }
        // A second click while loading continues from the requested visit.
        let step = if self.traversal.is_none() && self.between && offset > 0 {
            offset - 1
        } else {
            offset
        };
        let pos = self.traversal.unwrap_or(self.index).checked_add_signed(step)?;
        self.entries.get(pos).map(|url| (pos, url.as_str()))
    }

    pub fn begin_traversal(&mut self, pos: usize) {
        self.traversal = Some(pos);
    }

    pub fn traversal(&self) -> Option<usize> {
        self.traversal
    }

    pub fn cancel_traversal(&mut self) {
        self.traversal = None;
    }

    /// Commit the selection only when the requested page replaces the old one.
    pub fn record(&mut self, url: &str, replace: bool, places: &mut Places) {
        if let Some(pos) = self.traversal.take() {
            self.select(pos);
        }
        // Scripts may push independent states for the same URL with update().
        if self.url() != Some(url) {
            self.update(url, replace, places);
        }
    }

    pub fn select(&mut self, pos: usize) {
        self.cancel_traversal();
        self.index = pos;
        self.between = false;
    }

    pub fn update(&mut self, url: &str, replace: bool, places: &mut Places) {
        self.cancel_traversal();
        let private = libwebview::url_privacy::sign_in(url);
        if replace {
            match (self.current(), private) {
                (Some(i), false) => self.entries[i] = String::from(url),
                (Some(i), true) => {
                    self.entries.remove(i);
                    places.removed(i);
                }
                (None, false) => {
                    self.entries.insert(self.index, String::from(url));
                    places.inserted(self.index);
                }
                (None, true) => {}
            }
        } else {
            // A new navigation discards Forward, even if it cannot be revisited.
            if self.current().is_some() {
                self.index += 1;
            }
            self.entries.truncate(self.index);
            places.added(self.index);
            if !private {
                self.entries.push(String::from(url));
            }
        }
        self.between = private;
    }
}
