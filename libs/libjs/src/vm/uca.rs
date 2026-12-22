// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Unicode Collation Algorithm — primary-weight comparison.
//!
//! Implements UTS #10 *Level 1* collation:
//!
//!   1. Map each input codepoint to its primary weight(s) using either
//!      - the runtime-loaded full BMP table from
//!        `/System/share/collation/uca.bin`, or
//!      - the embedded fallback table for Latin-1 + Latin Extended-A
//!        (`uca_latin_table::LATIN_PRIMARY_WEIGHTS`).
//!   2. Drop ignorable elements (primary == 0).
//!   3. Compare the resulting weight sequences lexicographically.
//!
//! Codepoints not present in either table fall back to using the codepoint
//! value itself as a weight, so unknown characters sort consistently
//! (although not necessarily in true UCA order).
//!
//! Secondary/tertiary weights (case, diacritic priorities) are not
//! considered — that is sufficient to make `localeCompare` produce
//! human-expected ordering for European text such as
//! `["Apfel", "Äpfel", "Banane"]`.

use alloc::vec::Vec;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicPtr, Ordering};

use super::uca_latin_table::LATIN_PRIMARY_WEIGHTS;

const UCA_FILE_PATH: &str = "/System/share/collation/uca.bin";
const MAGIC: &[u8; 4] = b"UCA1";

#[cfg(all(not(feature = "host"), target_os = "none"))]
fn read_file(path: &str) -> Option<Vec<u8>> {
    anyos_std::fs::read_to_vec(path).ok()
}

#[cfg(all(not(feature = "host"), not(target_os = "none")))]
fn read_file(_path: &str) -> Option<Vec<u8>> {
    // Host test build without the `host` feature: no UCA data file available.
    None
}

#[cfg(feature = "host")]
fn read_file(path: &str) -> Option<Vec<u8>> {
    // On the host build the kernel rootfs is not mounted, so allow overriding
    // the data file via the LIBJS_UCA_FILE environment variable. This is the
    // mechanism used by surf-host and the test262 runner.
    if let Ok(p) = std::env::var("LIBJS_UCA_FILE") {
        if let Some(v) = anyos_std::fs::read_to_vec(&p) {
            return Some(v);
        }
    }
    anyos_std::fs::read_to_vec(path)
}

/// One row of the loaded full-BMP table: codepoint + up to two primaries.
#[derive(Clone, Copy)]
struct Entry {
    cp: u32,
    p1: u16,
    p2: u16,
}

/// Publish a fully parsed table once. Simultaneous VM startups may load
/// independently, without a lock across file I/O or partially visible data.
static TABLE: AtomicPtr<Vec<Entry>> = AtomicPtr::new(core::ptr::null_mut());

fn get_table() -> &'static [Entry] {
    let mut published = TABLE.load(Ordering::Acquire);
    if published.is_null() {
        let local = Box::into_raw(Box::new(try_load_file().unwrap_or_default()));
        published = match TABLE.compare_exchange(
            core::ptr::null_mut(), local, Ordering::AcqRel, Ordering::Acquire,
        ) {
            Ok(_) => local,
            Err(winner) => {
                // SAFETY: this allocation was never published.
                unsafe { drop(Box::from_raw(local)) };
                winner
            }
        };
    }
    // SAFETY: The winning table is immutable and retained for process lifetime.
    unsafe { &*published }
}

fn try_load_file() -> Option<Vec<Entry>> {
    // anyos_std::fs::read_to_vec returns Result on the kernel target and
    // Option in the host build — normalise via a tiny helper.
    let bytes = read_file(UCA_FILE_PATH)?;
    if bytes.len() < 16 || &bytes[0..4] != MAGIC {
        return None;
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != 1 {
        return None;
    }
    let count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let body = &bytes[16..];
    if body.len() < count * 8 {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * 8;
        let cp = u32::from_le_bytes([body[off], body[off + 1], body[off + 2], body[off + 3]]);
        let p1 = u16::from_le_bytes([body[off + 4], body[off + 5]]);
        let p2 = u16::from_le_bytes([body[off + 6], body[off + 7]]);
        entries.push(Entry { cp, p1, p2 });
    }
    Some(entries)
}

/// Look up the primary weight pair for a codepoint. The returned tuple is
/// `(primary1, primary2)` — `primary1 == 0` means ignorable; `primary2 != 0`
/// indicates a two-element expansion.
fn lookup_primary(cp: u32) -> (u16, u16) {
    // Fast path: embedded Latin range, always available.
    if cp < 0x180 {
        let row = LATIN_PRIMARY_WEIGHTS[cp as usize];
        return (row[0], row[1]);
    }
    // Runtime-loaded full BMP table.
    let table = get_table();
    if !table.is_empty() {
        if let Ok(idx) = table.binary_search_by_key(&cp, |e| e.cp) {
            let e = table[idx];
            return (e.p1, e.p2);
        }
    }
    // Last-resort fallback: use the codepoint itself, biased into the
    // u16 range. This keeps unknown characters sorting consistently and
    // strictly after every entry from the real table (which never exceed
    // ~0x73C2 in current UCA).
    let synth = if cp <= 0xFFFF {
        0x8000_u32.saturating_add(cp).min(0xFFFF) as u16
    } else {
        0xFFFF
    };
    (synth, 0)
}

/// Compare two strings using UCA Level-1 (primary-weight) comparison.
/// Returns `-1`, `0`, or `1` like `String::cmp`.
pub fn compare_primary(a: &str, b: &str) -> core::cmp::Ordering {
    let mut ai = a.chars();
    let mut bi = b.chars();
    let mut a_extra: Option<u16> = None;
    let mut b_extra: Option<u16> = None;
    loop {
        let aw = if let Some(p) = a_extra.take() {
            Some(p)
        } else {
            next_weight(&mut ai, &mut a_extra)
        };
        let bw = if let Some(p) = b_extra.take() {
            Some(p)
        } else {
            next_weight(&mut bi, &mut b_extra)
        };
        match (aw, bw) {
            (None, None) => return core::cmp::Ordering::Equal,
            (None, Some(_)) => return core::cmp::Ordering::Less,
            (Some(_), None) => return core::cmp::Ordering::Greater,
            (Some(x), Some(y)) => match x.cmp(&y) {
                core::cmp::Ordering::Equal => continue,
                ord => return ord,
            },
        }
    }
}

/// How far strings must differ for `Intl.Collator` to tell them apart.
#[derive(Clone, Copy)]
pub struct Strength {
    pub accents: bool,
    pub case: bool,
    /// Compare runs of digits by their value.
    pub numeric: bool,
}

/// Compare letters first, then accents, then case (lower case first).
pub fn compare(a: &str, b: &str, strength: Strength) -> core::cmp::Ordering {
    use core::cmp::Ordering;
    let letters = if strength.numeric { compare_numeric(a, b) } else { compare_primary(a, b) };
    letters
        .then_with(|| if strength.accents { compare_accents(a, b) } else { Ordering::Equal })
        .then_with(|| if strength.case { compare_case(a, b) } else { Ordering::Equal })
}

/// Split off the leading run of digits, or of anything else.
fn split_run(text: &str) -> (&str, &str, bool) {
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    let end = text.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(text.len());
    (&text[..end], &text[end..], digits)
}

fn compare_numeric(mut a: &str, mut b: &str) -> core::cmp::Ordering {
    while !a.is_empty() && !b.is_empty() {
        let (left, rest_a, digits_a) = split_run(a);
        let (right, rest_b, digits_b) = split_run(b);
        let order = if digits_a && digits_b {
            let (left, right) = (left.trim_start_matches('0'), right.trim_start_matches('0'));
            left.len().cmp(&right.len()).then_with(|| left.cmp(right))
        } else {
            compare_primary(left, right)
        };
        if order.is_ne() {
            return order;
        }
        (a, b) = (rest_a, rest_b);
    }
    a.len().min(1).cmp(&b.len().min(1))
}

/// Case-folded characters with equal letters differ only in their accents.
fn compare_accents(a: &str, b: &str) -> core::cmp::Ordering {
    let folded = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<alloc::string::String>();
    let (a, b) = (folded(a), folded(b));
    // Plain letters come before accented ones and expansions such as ß.
    let mut pairs = a.chars().zip(b.chars()).skip_while(|(x, y)| x == y);
    match pairs.next() {
        Some((x, y)) => x.is_ascii().cmp(&y.is_ascii()).reverse().then_with(|| x.cmp(&y)),
        None => a.len().cmp(&b.len()),
    }
}

fn compare_case(a: &str, b: &str) -> core::cmp::Ordering {
    a.chars().zip(b.chars()).find(|(x, y)| x != y)
        .map_or(core::cmp::Ordering::Equal, |(x, y)| x.is_uppercase().cmp(&y.is_uppercase()))
}

/// Pull the next non-ignorable primary weight from `iter`. If a codepoint
/// expands into two weights, the second is stashed into `extra` and
/// returned by the next call.
fn next_weight(iter: &mut core::str::Chars<'_>, extra: &mut Option<u16>) -> Option<u16> {
    for ch in iter.by_ref() {
        let (p1, p2) = lookup_primary(ch as u32);
        if p1 == 0 {
            continue;
        }
        if p2 != 0 {
            *extra = Some(p2);
        }
        return Some(p1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cmp::Ordering;

    #[test]
    fn latin_basics() {
        assert_eq!(compare_primary("a", "b"), Ordering::Less);
        assert_eq!(compare_primary("a", "A"), Ordering::Equal); // L1 ignores case
        assert_eq!(compare_primary("apfel", "äpfel"), Ordering::Equal);
        assert_eq!(compare_primary("apfel", "banane"), Ordering::Less);
    }

    #[test]
    fn sharp_s_expands_to_ss() {
        assert_eq!(compare_primary("straße", "strasse"), Ordering::Equal);
        assert_eq!(compare_primary("straße", "strasze"), Ordering::Less);
    }
}
