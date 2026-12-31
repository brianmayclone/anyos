//! Values of form fields as text, as the document has them.
use super::*;

/// Format a range slider value as a decimal string.
/// Pack a date/time ISO string into the DateTimePicker u32 format.
pub(crate) fn pack_datetime(year: u32, month: u32, day: u32, hour: u32, minute: u32) -> u32 {
    (minute & 0x3F)
        | ((hour & 0x1F) << 6)
        | ((day & 0x1F) << 11)
        | ((month & 0x0F) << 16)
        | ((year & 0xFFF) << 20)
}

/// Parse a value attribute string into a packed DateTimePicker u32.
pub(crate) fn parse_value_to_packed(val: &str, kind: FormFieldKind) -> u32 {
    match kind {
        FormFieldKind::Date => {
            // "YYYY-MM-DD"
            let b = val.as_bytes();
            if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
                let y = parse_decimal(&b[0..4]);
                let m = parse_decimal(&b[5..7]);
                let d = parse_decimal(&b[8..10]);
                pack_datetime(y, m, d, 0, 0)
            } else {
                0
            }
        }
        FormFieldKind::Time => {
            // "HH:MM"
            let b = val.as_bytes();
            if b.len() >= 5 && b[2] == b':' {
                let h = parse_decimal(&b[0..2]);
                let mi = parse_decimal(&b[3..5]);
                pack_datetime(0, 0, 0, h, mi)
            } else {
                0
            }
        }
        FormFieldKind::DatetimeLocal => {
            // "YYYY-MM-DDThh:mm"
            let parts: Vec<&str> = val.split('T').collect();
            if parts.len() >= 2 {
                let db = parts[0].as_bytes();
                let tb = parts[1].as_bytes();
                if db.len() >= 10 && tb.len() >= 5 {
                    let y = parse_decimal(&db[0..4]);
                    let mo = parse_decimal(&db[5..7]);
                    let d = parse_decimal(&db[8..10]);
                    let h = parse_decimal(&tb[0..2]);
                    let mi = parse_decimal(&tb[3..5]);
                    pack_datetime(y, mo, d, h, mi)
                } else {
                    0
                }
            } else {
                0
            }
        }
        FormFieldKind::Month => {
            // "YYYY-MM"
            let b = val.as_bytes();
            if b.len() >= 7 && b[4] == b'-' {
                let y = parse_decimal(&b[0..4]);
                let m = parse_decimal(&b[5..7]);
                pack_datetime(y, m, 1, 0, 0)
            } else {
                0
            }
        }
        FormFieldKind::Week => {
            // "YYYY-Www"
            let b = val.as_bytes();
            if b.len() >= 8 && b[4] == b'-' && b[5] == b'W' {
                let y = parse_decimal(&b[0..4]);
                let w = parse_decimal(&b[6..8]);
                pack_datetime(y, 1, w, 0, 0) // store week as day
            } else {
                0
            }
        }
        _ => 0,
    }
}

pub(crate) fn parse_decimal(b: &[u8]) -> u32 {
    let mut n: u32 = 0;
    for &c in b {
        if c >= b'0' && c <= b'9' {
            n = n * 10 + (c - b'0') as u32;
        }
    }
    n
}

/// Unpack DatePicker/DateTimePicker state and format as ISO date string.
/// Bit layout: minute(0-5), hour(6-10), day(11-15), month(16-19), year(20-31).
pub(crate) fn unpack_datetime(packed: u32) -> (u32, u32, u32, u32, u32) {
    let minute = packed & 0x3F;
    let hour = (packed >> 6) & 0x1F;
    let day = (packed >> 11) & 0x1F;
    let month = (packed >> 16) & 0x0F;
    let year = (packed >> 20) & 0xFFF;
    (year, month, day, hour, minute)
}

/// The value of a date or time field: what the user picked, otherwise what the
/// document has. A date without all of its parts is no value.
pub(crate) fn picked_date(packed: u32, document: &str, kind: FormFieldKind) -> String {
    let (year, month, day, _, _) = unpack_datetime(packed);
    let complete = if kind == FormFieldKind::Time {
        packed != 0 || document.starts_with("00:00")
    } else {
        year != 0 && month != 0 && (day != 0 || kind == FormFieldKind::Week)
    };
    if !complete {
        return String::new();
    }
    if packed == parse_value_to_packed(document, kind) {
        return document.into();
    }
    match kind {
        FormFieldKind::Time => format_packed_time(packed),
        FormFieldKind::DatetimeLocal => {
            format!("{}T{}", format_packed_date(packed, FormFieldKind::Date), format_packed_time(packed))
        }
        _ => format_packed_date(packed, kind),
    }
}

pub(crate) fn format_packed_date(packed: u32, kind: FormFieldKind) -> String {
    let (year, month, day, _, _) = unpack_datetime(packed);
    match kind {
        FormFieldKind::Month => format!("{year:04}-{month:02}"),
        // The day holds the number of the week.
        FormFieldKind::Week => format!("{year:04}-W{:02}", day.max(1)),
        _ => format!("{year:04}-{month:02}-{day:02}"),
    }
}

pub(crate) fn format_packed_time(packed: u32) -> String {
    let (_, _, _, hour, minute) = unpack_datetime(packed);
    let mut s = String::new();
    format_u32_padded(&mut s, hour, 2);
    s.push(':');
    format_u32_padded(&mut s, minute, 2);
    s
}

/// Append a u32 as a zero-padded decimal with exactly `width` digits.
pub(crate) fn format_u32_padded(s: &mut String, n: u32, width: usize) {
    let mut buf = [b'0'; 8];
    let mut v = n;
    let mut i = width;
    while i > 0 {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    for &b in &buf[..width] {
        s.push(b as char);
    }
}

pub(crate) fn format_range_value(v: f32) -> String {
    let mut s = String::new();
    if v < 0.0 {
        s.push('-');
    }
    let abs_v = if v < 0.0 { -v } else { v };
    let i = abs_v as u32;
    let frac = ((abs_v - i as f32) * 100.0 + 0.5) as u32;
    format_u32_into(&mut s, i);
    if frac > 0 {
        s.push('.');
        if frac < 10 {
            s.push('0');
        }
        format_u32_into(&mut s, frac);
        // Strip trailing zero.
        if s.ends_with('0') {
            s.pop();
        }
    }
    s
}

pub(crate) fn color_to_hex(color: u32) -> String {
    let r = (color >> 16) & 0xFF;
    let g = (color >> 8) & 0xFF;
    let b = color & 0xFF;
    let mut hex = String::from("#");
    let hex_digit = |n: u32| -> char {
        if n < 10 {
            (b'0' + n as u8) as char
        } else {
            (b'a' + (n - 10) as u8) as char
        }
    };
    hex.push(hex_digit(r >> 4));
    hex.push(hex_digit(r & 0xF));
    hex.push(hex_digit(g >> 4));
    hex.push(hex_digit(g & 0xF));
    hex.push(hex_digit(b >> 4));
    hex.push(hex_digit(b & 0xF));
    hex
}

pub(crate) fn hsv_to_rgb_u32(h_deg: u32, s: u32, v: u32) -> u32 {
    let h = h_deg % 360;
    let region = h / 60;
    let remainder = (h % 60) * 255 / 60;
    let p = v.saturating_mul(255 - s) / 255;
    let q = v.saturating_mul(255 - (s.saturating_mul(remainder) / 255)) / 255;
    let t = v.saturating_mul(255 - (s.saturating_mul(255 - remainder) / 255)) / 255;
    let (r, g, b) = match region {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    0xFF000000 | (r << 16) | (g << 8) | b
}

/// Append a u32 as decimal text.
pub(crate) fn format_u32_into(s: &mut String, mut n: u32) {
    if n == 0 {
        s.push('0');
        return;
    }
    let start = s.len();
    while n > 0 {
        s.push((b'0' + (n % 10) as u8) as char);
        n /= 10;
    }
    // Reverse the digits we just pushed.
    let bytes = unsafe { s.as_bytes_mut() };
    bytes[start..].reverse();
}

/// Append an i32 as decimal text.
pub(crate) fn format_i32_into(s: &mut String, n: i32) {
    if n < 0 {
        s.push('-');
        format_u32_into(s, (-(n as i64)) as u32);
    } else {
        format_u32_into(s, n as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_is_empty_until_all_of_it_is_chosen() {
        use FormFieldKind::*;
        for kind in [Date, Month, Week, Time, DatetimeLocal] {
            assert_eq!(picked_date(0, "", kind), "");
        }
        assert_eq!(picked_date(pack_datetime(0, 1, 5, 0, 0), "", Date), "");
        assert_eq!(picked_date(pack_datetime(2027, 1, 5, 0, 0), "", Date), "2027-01-05");
        assert_eq!(picked_date(pack_datetime(2027, 1, 5, 8, 30), "", DatetimeLocal), "2027-01-05T08:30");
        assert_eq!(picked_date(pack_datetime(0, 0, 0, 8, 30), "", Time), "08:30");
    }

    #[test]
    fn a_picked_date_reads_back_the_same() {
        use FormFieldKind::*;
        for (packed, kind, text) in [
            (pack_datetime(2027, 1, 5, 0, 0), Week, "2027-W05"),
            (pack_datetime(2027, 4, 1, 0, 0), Month, "2027-04"),
            (pack_datetime(2027, 4, 30, 0, 0), Date, "2027-04-30"),
            (pack_datetime(2027, 4, 30, 23, 59), DatetimeLocal, "2027-04-30T23:59"),
            (pack_datetime(0, 0, 0, 7, 5), Time, "07:05"),
        ] {
            assert_eq!(picked_date(packed, "", kind), text);
            assert_eq!(parse_value_to_packed(text, kind), packed);
        }
    }

    #[test]
    fn a_date_nobody_changed_stays_as_the_document_has_it() {
        use FormFieldKind::*;
        for (text, kind) in [
            ("2027-02-03", Date), ("2027-02", Month), ("2027-W32", Week), ("2027-W53", Week),
            ("00:00", Time), ("12:15:30", Time), ("2027-02-03T04:05:06", DatetimeLocal),
        ] {
            assert_eq!(picked_date(parse_value_to_packed(text, kind), text, kind), text);
        }
    }
}
