//! Numbers, sizes and dates the way a language writes them.
use alloc::{format, string::String};

/// The mark before the fraction. Swiss German writes a point.
fn mark(lang: &str) -> char {
    if matches!(lang, "de" | "fr" | "it") { ',' } else { '.' }
}

/// A number with one place after the mark, given in tenths.
pub fn decimal(tenths: u64, lang: &str) -> String {
    format!("{}{}{}", tenths / 10, mark(lang), tenths % 10)
}

/// The size of a file: "512 B", "340 KB", "1.2 MB".
pub fn size(bytes: u64, lang: &str) -> String {
    const MB: u64 = 1 << 20;
    match bytes {
        0..1024 => format!("{} B", bytes),
        1024..MB => format!("{} KB", bytes / 1024),
        _ => {
            let (unit, name) = [(1u64 << 40, "TB"), (1 << 30, "GB")]
                .into_iter()
                .find(|u| bytes >= u.0)
                .unwrap_or((MB, "MB"));
            let tenths = bytes / unit * 10 + (bytes % unit) * 10 / unit;
            format!("{} {}", decimal(tenths, lang), name)
        }
    }
}

/// A day: "24.12.2026", "24/12/2026" or "2026-12-24".
pub fn date(year: i32, month: u32, day: u32, lang: &str) -> String {
    match lang {
        "de" | "gsw" => format!("{:02}.{:02}.{:04}", day, month, year),
        "fr" | "it" => format!("{:02}/{:02}/{:04}", day, month, year),
        _ => format!("{:04}-{:02}-{:02}", year, month, day),
    }
}
