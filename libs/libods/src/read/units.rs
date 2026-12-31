//! Lengths, dates and times as ODF writes them.
use libnumfmt::date::checked;

/// `2.5cm` in points.
pub fn points(text: &str) -> Option<f64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic())?;
    let number: f64 = text[..split].parse().ok()?;
    let factor = match &text[split..] {
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "px" => 0.75,
        _ => return None,
    };
    Some(number * factor).filter(|n| n.is_finite() && n.abs() < 100_000.0)
}

/// In 1/914400 inch, rounded to whole pixels so that a width does not drift by being saved.
pub fn emu(text: &str) -> Option<u32> {
    let pixels = (points(text)?.max(0.0) / 0.75 * 8.0 + 0.5) as u32;
    Some(pixels.saturating_mul(9525) / 8)
}

/// `#rrggbb`. `None` for `transparent` and automatic.
pub fn colour(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#').filter(|d| d.len() == 6)?;
    u32::from_str_radix(digits, 16).ok()
}

/// `2026-12-31T18:30:00` as days since 1899-12-30, or since 1904.
pub fn date(text: &str, from_1904: bool) -> Option<f64> {
    let (day, time) = text.trim().split_once('T').unwrap_or((text.trim(), ""));
    let mut parts = day.splitn(3, '-');
    let year = parts.next()?.parse().ok()?;
    let days = checked(year, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)?;
    let mut fraction = 0.0;
    for (part, seconds) in time.trim_end_matches('Z').splitn(3, ':').zip([3600.0, 60.0, 1.0]) {
        if !part.is_empty() {
            fraction += part.parse::<f64>().ok()? * seconds;
        }
    }
    (0.0..=86_400.0).contains(&fraction).then_some((days - if from_1904 { 1462 } else { 0 }) as f64 + fraction / 86_400.0)
}

/// `PT12H30M05.5S` as a part of a day.
pub fn duration(text: &str) -> Option<f64> {
    let (minus, text) = match text.trim().strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.trim()),
    };
    let mut rest = text.strip_prefix('P')?;
    let mut seconds = 0.0;
    let mut in_time = false;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('T') {
            (in_time, rest) = (true, after);
            continue;
        }
        let end = rest.find(|c: char| c.is_ascii_alphabetic())?;
        let number: f64 = rest[..end].replace(',', ".").parse().ok()?;
        seconds += number * match (&rest[end..=end], in_time) {
            ("D", false) => 86_400.0,
            ("H", true) => 3600.0,
            ("M", true) => 60.0,
            ("S", true) => 1.0,
            _ => return None,
        };
        rest = &rest[end + 1..];
    }
    let days = seconds / 86_400.0;
    days.is_finite().then_some(if minus { -days } else { days })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_dates_and_times() {
        assert_eq!(points("2.54cm"), Some(72.0));
        assert_eq!(emu("1in"), Some(914_400));
        assert_eq!((points("5"), points("5%"), points("cm")), (None, None, None));
        assert_eq!(date("2026-12-31T12:00:00", false), Some(46387.5));
        assert_eq!(date("1904-01-02", true), Some(1.0));
        assert_eq!(date("2026-02-30", false), None);
        assert_eq!(duration("PT36H00M00S"), Some(1.5));
        assert_eq!(duration("-P1DT12H"), Some(-1.5));
        assert_eq!((duration("PT"), duration("P5X"), duration("")), (Some(0.0), None, None));
        assert_eq!(colour("#FF8800"), Some(0xFF8800));
        assert_eq!(colour("transparent"), None);
    }
}
