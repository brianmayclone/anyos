// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Host-mode i18n — identity translation (returns key as-is).

pub fn init() {}

pub fn t(key: &str) -> &str {
    key
}

pub fn either(en: &'static str, _german: &'static str) -> &'static str {
    en
}

pub fn lang() -> &'static str {
    "en"
}

/// A number with one place after the mark, given in tenths.
pub fn decimal(tenths: u64) -> String {
    crate::quantity::decimal(tenths, lang())
}
