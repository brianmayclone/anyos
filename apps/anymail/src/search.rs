// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Full-text search in message bodies.
//!
//! The list search (`apply_filters`) matches sender, subject and preview.
//! When "search message text" is on, the remaining messages of the folder
//! are scanned in small slices from a timer, so the window stays responsive;
//! matching batches are grouped with the existing header results.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use crate::mail::message::MessageSummary;
use crate::storage::maildir;

/// Messages scanned per timer tick.
const SLICE: usize = 12;
/// Upper bound per folder; larger folders are searched newest-first.
const MAX_SCAN: usize = 5000;
/// Shorter queries match nearly everything and are not worth a scan.
pub(crate) const MIN_QUERY: usize = 3;

struct Scan {
    account: usize,
    folder: String,
    needle: Vec<u8>,
    /// Messages still to check (checked from the back).
    queue: Vec<MessageSummary>,
    total: usize,
    found: usize,
}

/// "Search message text" is switched on.
pub(crate) static BODY: AtomicBool = AtomicBool::new(false);

static mut SCAN: Option<Scan> = None;

fn scan() -> &'static mut Option<Scan> {
    unsafe { &mut *core::ptr::addr_of_mut!(SCAN) }
}

/// Stop a running scan.
pub(crate) fn cancel() {
    *scan() = None;
}

pub(crate) fn running() -> bool {
    scan().is_some()
}

/// Start scanning `candidates` (messages not yet matched by the header
/// search) for `query`.
pub(crate) fn start(candidates: Vec<MessageSummary>, query: &str) {
    let needle: Vec<u8> = query.trim().bytes().map(|b| b.to_ascii_lowercase()).collect();
    let a = crate::app();
    if needle.len() < MIN_QUERY || candidates.is_empty() {
        cancel();
        return;
    }
    // Newest messages first: the queue is consumed from the back.
    let mut queue = candidates;
    queue.sort_by_cached_key(|m| (crate::mail::rfc2822::sort_key(&m.date), m.uid));
    if queue.len() > MAX_SCAN {
        let cut = queue.len() - MAX_SCAN;
        queue.drain(..cut);
    }
    let total = queue.len();
    *scan() = Some(Scan {
        account: a.current_account,
        folder: a.current_folder.clone(),
        needle,
        queue,
        total,
        found: 0,
    });
    status(0, total, 0);
}

fn status(done: usize, total: usize, found: usize) {
    let t = anyos_std::i18n::t;
    crate::set_status(&format!(
        "{} {}/{} - {} {}",
        t("Searching message text:"),
        done,
        total,
        found,
        t("found")
    ));
}

/// Case-insensitive (ASCII) substring test; `needle` is already lowercase.
fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    let first = needle[0];
    let last_start = hay.len() - needle.len();
    let mut i = 0;
    while i <= last_start {
        if hay[i].to_ascii_lowercase() == first
            && hay[i + 1..i + needle.len()]
                .iter()
                .zip(&needle[1..])
                .all(|(h, n)| h.to_ascii_lowercase() == *n)
        {
            return true;
        }
        i += 1;
    }
    false
}

fn body_matches(raw: &[u8], needle: &[u8]) -> bool {
    // Plain 7bit/8bit bodies are found directly in the source.
    if contains_ci(raw, needle) {
        return true;
    }
    // Encoded bodies need decoding first.
    if contains_ci(raw, b"base64") || contains_ci(raw, b"quoted-printable") {
        let full = crate::mail::mime::parse_message(raw);
        return contains_ci(full.text_body.as_bytes(), needle)
            || contains_ci(full.html_body.as_bytes(), needle);
    }
    false
}

/// Timer callback: check the next slice of messages.
pub(crate) fn tick() {
    let Some(s) = scan().as_mut() else { return };
    let a = crate::app();
    // The user switched folder or account: this scan is obsolete.
    if s.account != a.current_account || s.folder != a.current_folder {
        cancel();
        return;
    }
    let previous = a.messages.len();
    for _ in 0..SLICE {
        let Some(msg) = s.queue.pop() else { break };
        if !crate::passes_flag_filters(&msg) {
            continue;
        }
        let Some((account, folder)) = crate::message_source::location(a, &msg) else { continue };
        if crate::extras::get().is_snoozed(&account.id, folder, msg.uid) {
            continue;
        }
        let path = maildir::message_path(&a.base_dir, &account.id, folder, msg.uid);
        let Some(raw) = maildir::load_message(&path) else { continue };
        if body_matches(&raw, &s.needle) {
            s.found += 1;
            a.messages.push(msg);
        }
    }
    let (done, total, found) = (s.total - s.queue.len(), s.total, s.found);
    if a.messages.len() != previous {
        crate::ui::list::regroup_body_hits(previous);
    }
    if s.queue.is_empty() {
        if found != 0 {
            crate::ui::list::update_filter_summary();
        }
        let t = anyos_std::i18n::t;
        crate::set_status(&format!(
            "{} {} {}",
            t("Message text search finished:"),
            found,
            t("additional matches")
        ));
        cancel();
    } else {
        status(done, total, found);
    }
}
