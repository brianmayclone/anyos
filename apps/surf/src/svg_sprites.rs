// SPDX-License-Identifier: MIT

//! External SVG <use> documents for one page. A decoded image cannot
//! substitute for the original symbol definitions when inline icons resize.

use alloc::string::String;
use alloc::vec::Vec;

pub(crate) const PREFIX: &str = "surf-internal:sprite:";
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_DOCUMENTS: usize = 16;

#[derive(Default)]
pub(crate) struct SpriteStore {
    entries: Vec<(String, String)>,
    bytes: usize,
}

impl SpriteStore {
    pub(crate) fn request(&mut self, src: &str) -> bool {
        if self.entries.len() >= MAX_DOCUMENTS
            || self.entries.iter().any(|(url, _)| url == src)
        {
            return false;
        }
        self.entries.push((String::from(src), String::new()));
        true
    }

    /// The caller checks the page generation before handing us the body.
    /// Ignore ordinary images, duplicates and over-budget sprite responses.
    pub(crate) fn finish(&mut self, src: &str, body: Vec<u8>) -> bool {
        if body.is_empty() || body.len() > MAX_BYTES - self.bytes {
            return false;
        }
        let Some((_, text)) = self.entries.iter_mut().find(|(url, _)| url == src) else {
            return false;
        };
        if !text.is_empty() {
            return false;
        }
        let Ok(svg) = String::from_utf8(body) else {
            return false;
        };
        self.bytes += svg.len();
        *text = svg;
        true
    }

    pub(crate) fn loaded(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(url, text)| (url.as_str(), text.as_str()))
    }

    pub(crate) fn revision(&self) -> u64 {
        // Documents only transition from pending to loaded. Every successful
        // response increases bytes, invalidating stale inline raster hashes.
        self.bytes as u64
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}
