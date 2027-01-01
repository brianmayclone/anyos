//! Attributes as numbers and flags. What cannot be read counts as not there.
use core::str::FromStr;
use libopc::xml::Tag;
use libsheet::Area;
use alloc::vec::Vec;

pub fn flag(tag: &Tag, name: &str, usual: bool) -> bool {
    match tag.attr("", name) {
        Some("1" | "true" | "on") => true,
        Some("0" | "false" | "off") => false,
        _ => usual,
    }
}

pub fn number<T: FromStr>(tag: &Tag, name: &str) -> Option<T> {
    tag.attr("", name)?.trim().parse().ok()
}

pub fn finite(tag: &Tag, name: &str) -> Option<f64> {
    number::<f64>(tag, name).filter(|n| n.is_finite())
}

/// Points as 1/100 points, for sizes that make sense.
pub fn hundredths(points: f64) -> u32 {
    (points.clamp(0.0, 10_000.0) * 100.0 + 0.5) as u32
}

/// `A1:B2 C3`, at most as many areas as a file reasonably has.
pub fn areas(text: &str) -> Vec<Area> {
    text.split_ascii_whitespace().take(MOST_AREAS).filter_map(Area::parse).collect()
}

const MOST_AREAS: usize = 65_536;
