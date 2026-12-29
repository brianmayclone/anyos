// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What Surf writes to the log of the system. All users can read it, so it
//! names neither the pages that somebody visits nor what they say.

use alloc::string::String;
use libstd::sync::OnceLock;

/// Tests create this file to see the console of pages and all addresses. Only
/// an administrator can write there.
const ASKED: &str = "/System/surf-console";

pub(crate) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| anyos_std::fs::stat(ASKED, &mut [0; 7]) == 0)
}

pub(crate) fn clean(message: &str) -> String {
    let message = libwebview::url_privacy::diagnostic(message);
    if wanted() { String::from(message) } else { libwebview::url_privacy::without_addresses(message) }
}
