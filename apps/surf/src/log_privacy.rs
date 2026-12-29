// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What Surf writes to the log of the system. All users can read it, so it
//! names neither the pages that somebody visits nor what they say.

use alloc::string::String;
use libstd::sync::OnceLock;

/// Tests set `SURF_CONSOLE=1` to see the console of pages and all addresses.
pub(crate) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| {
        let mut value = [0u8; 4];
        anyos_std::env::get("SURF_CONSOLE", &mut value) == 1 && value[0] == b'1'
    })
}

pub(crate) fn clean(message: &str) -> String {
    let message = libwebview::url_privacy::diagnostic(message);
    if wanted() { String::from(message) } else { libwebview::url_privacy::without_addresses(message) }
}
