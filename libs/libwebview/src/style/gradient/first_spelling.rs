//! `-webkit-gradient(linear, from, to, stops)`, the first spelling of
//! gradients (Compatibility, section 3.2). Many older pages still have only
//! this one, or a newer one after it.
use crate::style::engine::split_comma_respecting_parens;
use alloc::{format, string::String, vec::Vec};

/// The same gradient in today's spelling. Radial ones are not translated.
pub(super) fn translated(text: &str) -> Option<String> {
    let inner = text.strip_prefix("-webkit-gradient(")?.strip_suffix(')')?;
    let parts = split_comma_respecting_parens(inner);
    let [kind, start, end, stops @ ..] = parts.as_slice() else { return None };
    if kind.trim() != "linear" {
        return None;
    }
    let (start, end) = (point(start)?, point(end)?);
    let across = ["", "right", "left"][side(start[0], end[0])];
    let down = ["", "bottom", "top"][side(start[1], end[1])];
    if across.is_empty() && down.is_empty() {
        return None;
    }
    let mut known: Vec<(f32, &str)> = Vec::new();
    for stop in stops {
        let (name, value) = stop.trim().strip_suffix(')')?.split_once('(')?;
        known.push(match name.trim() {
            "from" => (0.0, value.trim()),
            "to" => (1.0, value.trim()),
            "color-stop" => {
                let (place, color) = value.split_once(',')?;
                (share(place.trim())?, color.trim())
            }
            _ => return None,
        });
    }
    if known.is_empty() {
        return None;
    }
    known.sort_by(|a, b| a.0.total_cmp(&b.0));
    if known.len() == 1 {
        known.push(known[0]);
    }
    let mut out = format!("linear-gradient(to {across} {down}");
    for (place, color) in known {
        out.push_str(&format!(", {color} {}%", place * 100.0));
    }
    out.push(')');
    Some(out)
}

/// 0 for the same place, 1 for the way forward, 2 for the way back.
fn side(from: f32, to: f32) -> usize {
    if from < to { 1 } else if from > to { 2 } else { 0 }
}

fn point(text: &str) -> Option<[f32; 2]> {
    let mut words = text.split_ascii_whitespace();
    let place = [words.next()?, words.next()?].map(|word| match word {
        "left" | "top" => Some(0.0),
        "center" => Some(0.5),
        "right" | "bottom" => Some(1.0),
        _ => share(word),
    });
    Some([place[0]?, place[1]?]).filter(|_| words.next().is_none())
}

fn share(text: &str) -> Option<f32> {
    match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f32>().ok().map(|percent| percent / 100.0),
        None => text.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::translated;

    #[test]
    fn stops_are_sorted_and_the_points_become_a_side() {
        for (old, new) in [
            ("linear, left top, left bottom, from(rgb(5, 99, 193)), to(red)", "linear-gradient(to  bottom, rgb(5, 99, 193) 0%, red 100%)"),
            ("linear, 0% 0%, 100% 0%, to(red), color-stop(50%, blue), from(#fff)", "linear-gradient(to right , #fff 0%, blue 50%, red 100%)"),
            ("linear, right bottom, left top, color-stop(0.25, red), to(blue)", "linear-gradient(to left top, red 25%, blue 100%)"),
        ] {
            assert_eq!(translated(&alloc::format!("-webkit-gradient({old})")).as_deref(), Some(new));
            assert!(super::super::Gradient::parse(new, crate::style::FontSize::MEDIUM).is_some());
        }
        assert!(translated("-webkit-gradient(radial, 0 0, 5, 0 0, 9, from(red))").is_none());
        assert!(translated("-webkit-gradient(linear, left top, left top, from(red))").is_none());
    }
}
