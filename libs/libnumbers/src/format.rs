//! How numbers, dates and lengths of time are shown, as formats of XLSX files.
use alloc::{format, string::String};
use libiwork::value::{Decimal, Format, Value};

/// Days from the beginning of 1900, as sheets count them, to that of 2001
const FIRST_DAY: f64 = 36_892.0;

/// The number of a sheet for a time. `None` before March of 1900, where sheets have a day too
/// many or none at all, and after the year 9999.
pub fn day(seconds: f64) -> Option<f64> {
    let day = FIRST_DAY + seconds / 86_400.0;
    (61.0..2_958_466.0).contains(&day).then_some(day)
}

/// The format, and whether it says all that the file says.
pub fn code(value: &Value, format: Option<Format>) -> (String, bool) {
    let field = |id: u32| format.and_then(|format| format.0.number(id));
    match value {
        Value::Number(number) | Value::Currency(number) => match field(1).unwrap_or(0) {
            0 | 260 | 263 | 266 => ("General".into(), true),
            256 | 264 | 265 => (signs(format, *number, 0, "", ""), true),
            257 => {
                let sign = currency(format.and_then(|format| format.0.text(3)).as_deref().unwrap_or(""));
                (signs(format, *number, 0, "", &sign), true)
            }
            258 => (signs(format, *number, 2, "%", ""), true),
            259 => (format!("{}E+00", digits("0", places(format, *number, 0).unwrap_or(2))), true),
            // Digits to the base of ten
            269 if field(8) == Some(10) => ("General".into(), true),
            262 => (fraction(field(11).unwrap_or(0)), true),
            _ => ("General".into(), false),
        },
        Value::Date(seconds) => {
            let pattern = format.filter(|_| field(1) == Some(261)).and_then(|format| format.0.text(14));
            match pattern.as_deref().map(date) {
                Some((code, known)) if !code.is_empty() => (code, known),
                _ if seconds % 86_400.0 == 0.0 => ("yyyy-mm-dd".into(), true),
                _ => ("yyyy-mm-dd hh:mm".into(), true),
            }
        }
        // Numbers writes `1h 5m`.
        Value::Duration(seconds) => (if seconds % 1.0 == 0.0 { "[h]:mm:ss" } else { "[h]:mm:ss.000" }.into(), false),
        _ => ("General".into(), true),
    }
}

/// Places after the point. Without a number in the format it is as many as the number has.
fn places(format: Option<Format>, number: Decimal, shift: i32) -> Option<usize> {
    if let Some(places) = format.and_then(|format| format.0.number(2)).filter(|places| *places < 100) {
        return Some(places.min(30) as usize);
    }
    let (mut digits, mut exponent) = (number.digits, number.exponent.saturating_add(shift));
    while digits != 0 && digits % 10 == 0 {
        digits /= 10;
        exponent = exponent.saturating_add(1);
    }
    if digits == 0 { Some(0) } else { usize::try_from(exponent.min(0).unsigned_abs()).ok().filter(|places| *places <= 15) }
}

fn digits(whole: &str, places: usize) -> String {
    if places == 0 { whole.into() } else { format!("{whole}.{:0<places$}", "") }
}

/// With all that numbers, shares and currencies have in common
fn signs(format: Option<Format>, number: Decimal, shift: i32, after: &str, sign: &str) -> String {
    let Some(places) = places(format, number, shift) else { return "General".into() };
    let grouped = format.and_then(|format| format.0.flag(5)).unwrap_or(false);
    let mut plain = digits(if grouped { "#,##0" } else { "0" }, places) + after;
    if !sign.is_empty() {
        plain = format!("{plain}\\ {sign}");
    }
    match format.and_then(|format| format.0.number(4)) {
        Some(1) => format!("{plain};[Red]-{plain}"),
        Some(2) => format!("{plain};({plain})"),
        Some(3) => format!("{plain};[Red]({plain})"),
        _ => plain,
    }
}

fn currency(code: &str) -> String {
    let sign: String = match code {
        "EUR" => "€".into(),
        "USD" => "$".into(),
        "GBP" => "£".into(),
        "JPY" => "¥".into(),
        other => other.chars().filter(char::is_ascii_alphabetic).take(3).collect(),
    };
    if sign.is_empty() { sign } else { format!("[${sign}]") }
}

fn fraction(kind: u64) -> String {
    match kind as u32 {
        lower @ (2 | 4 | 8 | 10 | 16 | 100) => format!("# {}/{lower}", if lower > 9 { "??" } else { "?" }),
        0xFFFF_FFFF => "# ?/?".into(),
        0xFFFF_FFFD => "# ???/???".into(),
        _ => "# ??/??".into(),
    }
}

/// A pattern such as `d. MMMM y 'at' HH:mm`.
fn date(pattern: &str) -> (String, bool) {
    let (mut code, mut known) = (String::new(), true);
    let (mut quoted, mut twelve, mut half) = (false, false, false);
    let mut signs = pattern.chars().take(200).peekable();
    let letter = |code: &mut String, sign: char| match sign {
        ' ' | '-' | '.' | ',' | ':' | '/' => code.push(sign),
        // Narrow and unbreakable gaps
        '\u{a0}' | '\u{202f}' | '\u{2009}' => code.push(' '),
        '"' => code.push_str("\\\""),
        sign if !sign.is_control() => code.push_str(&format!("\"{sign}\"")),
        _ => {}
    };
    while let Some(sign) = signs.next() {
        if sign == '\'' {
            if signs.next_if_eq(&'\'').is_some() {
                letter(&mut code, '\'');
            } else {
                quoted = !quoted;
            }
            continue;
        }
        if quoted || !sign.is_ascii_alphabetic() {
            letter(&mut code, sign);
            continue;
        }
        let mut count = 1;
        while signs.next_if_eq(&sign).is_some() {
            count += 1;
        }
        let one_or_two = |one: &'static str, two: &'static str| if count == 1 { one } else { two };
        code.push_str(match sign {
            'y' | 'u' if count == 2 => "yy",
            'y' | 'u' => "yyyy",
            'M' | 'L' => ["m", "mm", "mmm", "mmmm", "mmmmm"][count.min(5) - 1],
            'd' => one_or_two("d", "dd"),
            'E' | 'c' if count < 4 => "ddd",
            'E' | 'c' => "dddd",
            'H' => one_or_two("h", "hh"),
            'h' => {
                twelve = true;
                one_or_two("h", "hh")
            }
            'm' => one_or_two("m", "mm"),
            's' => one_or_two("s", "ss"),
            'S' if code.ends_with("s.") => ["0", "00", "000"][count.min(3) - 1],
            'a' => {
                half = true;
                "AM/PM"
            }
            _ => {
                known = false;
                ""
            }
        });
    }
    (code, known && twelve == half)
}

#[cfg(test)]
mod tests {
    use super::*;
    use libiwork::proto::Message;

    fn shown(value: Value, fields: &[(u8, u64)], text: &str) -> String {
        let mut bytes = alloc::vec::Vec::new();
        for (id, number) in fields {
            bytes.push(id << 3);
            let mut number = *number;
            while number > 127 {
                bytes.push(number as u8 | 128);
                number >>= 7;
            }
            bytes.push(number as u8);
        }
        if !text.is_empty() {
            bytes.extend([if fields[0].1 == 261 { 14 } else { 3 } << 3 | 2, text.len() as u8]);
            bytes.extend(text.as_bytes());
        }
        code(&value, Some(Format(Message(&bytes)))).0
    }

    #[test]
    fn numbers() {
        let number = |digits, exponent| Value::Number(Decimal { digits, exponent });
        assert_eq!(shown(number(12345, -1), &[(1, 256), (2, 2), (5, 1)], ""), "#,##0.00");
        assert_eq!(shown(number(12340, -2), &[(1, 256), (2, 253)], ""), "0.0");
        assert_eq!(shown(number(1, -20), &[(1, 256), (2, 253)], ""), "General");
        assert_eq!(shown(number(5, 0), &[(1, 256), (2, 0), (4, 3)], ""), "0;[Red](0)");
        assert_eq!(shown(number(125, -3), &[(1, 258), (2, 253)], ""), "0.0%");
        assert_eq!(shown(number(5, 0), &[(1, 257), (2, 2), (5, 1)], "EUR"), "#,##0.00\\ [$€]");
        assert_eq!(shown(number(5, 0), &[(1, 257), (2, 2)], "X]\"Y"), "0.00\\ [$XY]");
        assert_eq!(shown(number(5, 0), &[(1, 259), (2, 3)], ""), "0.000E+00");
        assert_eq!(shown(number(54, -2), &[(1, 262), (11, 0xFFFF_FFFE)], ""), "# ??/??");
        assert_eq!(shown(number(54, -2), &[(1, 262), (11, 8)], ""), "# ?/8");
    }

    #[test]
    fn dates() {
        let date = |pattern: &str| shown(Value::Date(0.0), &[(1, 261)], pattern);
        assert_eq!(date("dd.MM.y"), "dd.mm.yyyy");
        assert_eq!(date("EEEE, d. MMMM y"), "dddd, d. mmmm yyyy");
        assert_eq!(date("M/d/yy h:mm a"), "m/d/yy h:mm AM/PM");
        assert_eq!(date("HH:mm 'Uhr'"), "hh:mm \"U\"\"h\"\"r\"");
        assert_eq!(super::date("QQQ y"), (" yyyy".into(), false));
        assert_eq!(day(0.0), Some(36_892.0));
        assert_eq!(day(347_241_600.0), Some(40_911.0));
        assert_eq!(day(-4e9), None);
    }
}
