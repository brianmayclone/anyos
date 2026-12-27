// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Host-mode i18n — identity translation (returns key as-is).

pub fn init() {}

pub fn t(key: &str) -> &str {
    key
}

/// Fills the `{}` places in order.
pub fn tf(key: &str, args: &[&dyn core::fmt::Display]) -> String {
    let mut parts = key.split("{}");
    let mut out = String::from(parts.next().unwrap_or_default());
    let mut args = args.iter();
    for part in parts {
        if let Some(arg) = args.next() {
            out.push_str(&arg.to_string());
        }
        out.push_str(part);
    }
    out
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
