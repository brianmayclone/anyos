//! Numbers with a fraction, written the way the language of the system does it.
use alloc::{format, string::String};

/// A number with this many places after the mark: "1.99" or "1,99".
pub fn fixed(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    // The system knows the mark, it stands between the digits of zero.
    match anyos_std::i18n::decimal(0).as_bytes() {
        [_, b',', ..] => text.replace('.', ","),
        _ => text,
    }
}
