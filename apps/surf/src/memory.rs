// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What Surf gives back when memory runs short.
//!
//! The decoded pictures are the largest part of most pages. Tabs in the
//! background can do without them: what they show is drawn already, and a
//! picture that is needed again comes from the cache on disk.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Pictures go once less than one part in this many is free.
const SCARCE: u32 = 3;
const PAUSE_MS: u32 = 1000;

fn scarce() -> bool {
    // Pages in total and free, followed by values that do not matter here.
    let mut record = [0u8; 28];
    if anyos_std::sys::sysinfo(0, &mut record) != 0 {
        return false;
    }
    let word = |at: usize| u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]);
    word(4) < word(0) / SCARCE
}

/// Called whenever pages have received something.
pub(crate) fn relieve() {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let st = crate::state();
    let now = anyos_std::sys::uptime_ms();
    if st.tabs.len() < 2 || now.wrapping_sub(LAST.load(Relaxed)) < PAUSE_MS {
        return;
    }
    LAST.store(now, Relaxed);
    if !scarce() {
        return;
    }
    let active = st.active_tab;
    for (index, tab) in st.tabs.iter_mut().enumerate() {
        // Pictures of local pages are not fetched a second time.
        if index == active || tab.current_url.is_none() {
            continue;
        }
        let bytes = tab.webview.release_pictures();
        if bytes > 0 {
            crate::surf_log!("[surf] memory is short: tab {} gives back {} KiB of pictures", index, bytes / 1024);
        }
    }
}
