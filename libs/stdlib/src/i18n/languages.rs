// SPDX-License-Identifier: MIT
//! Stable language IDs used by the installer, independent of list positions.
use alloc::{string::String, vec::Vec};

pub const CODES: [&str; 7] = ["en", "de", "fr", "it", "gsw", "es", "pl"];
const NAMES: [&str; CODES.len()] = [
    "English", "Deutsch", "Français", "Italiano", "Schwizerdütsch", "Español", "Polski",
];

pub fn choices(installed: impl Fn(&str) -> bool) -> (String, Vec<usize>) {
    let ids: Vec<_> = (0..CODES.len()).filter(|&id| id == 0 || installed(CODES[id])).collect();
    let names = ids.iter().map(|&id| NAMES[id]).collect::<Vec<_>>().join("|");
    (names, ids)
}

/// In a Polish date the month is in the genitive, unlike a calendar heading.
pub fn polish_month(month: u32) -> &'static str {
    const MONTHS: [&str; 12] = [
        "stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca",
        "lipca", "sierpnia", "września", "października", "listopada", "grudnia",
    ];
    MONTHS.get(month.wrapping_sub(1) as usize).copied().unwrap_or("")
}
