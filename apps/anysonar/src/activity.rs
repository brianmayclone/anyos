//! Pure model of the per-function history (device scans, ping, traceroute,
//! DNS). No I/O and no OS calls, so it is unit-testable on the host (see
//! tests/anysonar_activity.rs). Persistence lives in store.rs, the port
//! scanner keeps its own richer history in port_log.rs.
//!
//! Rules: oldest first in storage, at most `MAX_PER_KIND` entries per kind
//! (the oldest fall out), text fields are clamped so one run cannot blow up
//! the state file, and merging is idempotent.
use alloc::{string::String, vec::Vec};

pub const KINDS: [&str; 4] = ["scan", "ping", "trace", "dns"];
pub const MAX_PER_KIND: usize = 40;
pub const MAX_DETAIL: usize = 2000;
pub const MAX_FIELD: usize = 200;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// Network identity captured when this run completes. Empty for legacy data.
    pub network: String,
    pub kind: &'static str,
    /// Wall-clock label "YYYY-MM-DD HH:MM", sorts chronologically as text.
    pub at: String,
    pub target: String,
    pub summary: String,
    pub detail: String,
}

/// The static code of a kind name, `None` for anything unknown.
pub fn kind_code(s: &str) -> Option<&'static str> {
    KINDS.iter().copied().find(|k| *k == s)
}

/// At most `max` bytes, cut on a character boundary.
pub fn clamp(s: &str, max: usize) -> String {
    if s.len() <= max {
        return String::from(s);
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    String::from(&s[..end])
}

/// Build a bounded entry. `None` for an unknown kind or an empty summary.
pub fn make(kind: &str, at: &str, target: &str, summary: &str, detail: &str) -> Option<Entry> {
    let kind = kind_code(kind)?;
    if summary.trim().is_empty() {
        return None;
    }
    Some(Entry {
        network: String::new(),
        kind,
        at: clamp(at, MAX_FIELD),
        target: clamp(target.trim(), MAX_FIELD),
        summary: clamp(summary.trim(), MAX_FIELD),
        detail: clamp(detail, MAX_DETAIL),
    })
}

fn trim_kind(list: &mut Vec<Entry>, kind: &str) {
    let mut n = list.iter().filter(|e| e.kind == kind).count();
    while n > MAX_PER_KIND {
        if let Some(i) = list.iter().position(|e| e.kind == kind) {
            list.remove(i);
        }
        n -= 1;
    }
}

/// Append a new entry; the oldest of the same kind fall out beyond the limit.
pub fn push(list: &mut Vec<Entry>, e: Entry) {
    let kind = e.kind;
    list.push(e);
    trim_kind(list, kind);
}

/// Union with entries from another machine, keeping the chronological order.
/// An entry counts as present when kind, time, target and summary match, so
/// importing the same file twice changes nothing. Returns the added count.
pub fn merge(list: &mut Vec<Entry>, other: &[Entry]) -> usize {
    let mut added = 0;
    for e in other {
        let same = |x: &Entry| x.network == e.network && x.kind == e.kind && x.at == e.at && x.target == e.target && x.summary == e.summary;
        if !list.iter().any(same) {
            list.push(e.clone());
            added += 1;
        }
    }
    // Stable: entries of the same minute keep their relative order.
    list.sort_by(|a, b| a.at.cmp(&b.at));
    for k in KINDS {
        trim_kind(list, k);
    }
    added
}

/// Entries of one kind, newest first.
pub fn of_kind<'a>(list: &'a [Entry], kind: &str) -> Vec<&'a Entry> {
    list.iter().rev().filter(|e| e.kind == kind).collect()
}

/// Remove all entries of one kind.
pub fn clear_kind(list: &mut Vec<Entry>, kind: &str) {
    list.retain(|e| e.kind != kind);
}

/// German page name of a kind, used in titles.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "scan" => "Geräte-Scans",
        "ping" => "Ping-Läufe",
        "trace" => "Traceroutes",
        "dns" => "DNS-Abfragen",
        _ => "Verlauf",
    }
}
