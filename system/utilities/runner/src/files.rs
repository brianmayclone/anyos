// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Files of the user, from the index that `searchd` keeps in their home.

use anyos_std::{process, String, Vec};
use index_file::FileSource;
use libsearch::{format::Index, place, query::Hit};

#[path = "../../../../libs/libsearch/src/file.rs"]
mod index_file;

/// More than the list shows, because it has a share for each kind.
const MOST: usize = 40;

pub struct Files(Option<Index<FileSource>>);

impl Files {
    /// Opens the index of whoever runs this search. There is no way to name
    /// another user.
    pub fn open() -> Self {
        let mut buf = [0u8; 256];
        let n = process::gethomedir(process::getuid(), &mut buf) as usize;
        let home = buf.get(..n).and_then(|b| core::str::from_utf8(b).ok()).filter(|h| h.starts_with('/'));
        Files(home.and_then(|home| index_file::newest(&place::folder(home))))
    }

    pub fn search(&self, text: &str) -> Vec<Hit> {
        self.0.as_ref().map(|index| index.search(text, MOST)).unwrap_or_default()
    }
}

/// Format file size as human-readable string.
pub fn fmt_size(size: u64) -> String {
    anyos_std::i18n::size(size)
}
