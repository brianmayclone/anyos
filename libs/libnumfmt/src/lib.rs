//! Number formats of spreadsheets, dates, and numbers as people type them.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

use alloc::string::{String, ToString};

/// The shortest text that is exactly this number again, for files and formulas.
/// Very large and small ones get an exponent such as `1E+300`.
pub fn exact(number: f64) -> String {
    let size = number.abs();
    if number == 0.0 {
        return String::from("0");
    }
    if (1e-9..1e21).contains(&size) {
        return number.to_string();
    }
    let text = alloc::format!("{number:E}");
    match text.split_once('E') {
        Some((digits, power)) if !power.starts_with('-') => alloc::format!("{digits}E+{power}"),
        _ => text,
    }
}
