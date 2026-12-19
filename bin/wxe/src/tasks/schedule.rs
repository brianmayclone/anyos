//! Parsing and trigger calculations shared by the console and session runner.
extern crate alloc;
use alloc::{string::String, vec::Vec};

pub type Result<T> = core::result::Result<T, &'static str>;

pub fn words(raw: &str) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let mut chars = raw.chars().peekable();
    while chars.peek().is_some() {
        let mut quoted = false;
        let mut word = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                let mut count = 1;
                while chars.peek() == Some(&'\\') {
                    chars.next();
                    count += 1;
                }
                if chars.peek() == Some(&'"') {
                    word.extend(core::iter::repeat_n('\\', count / 2));
                    if count % 2 == 1 {
                        chars.next();
                        word.push('"');
                    }
                } else {
                    word.extend(core::iter::repeat_n('\\', count));
                }
            } else if c == '"' {
                quoted = !quoted;
            } else if c.is_ascii_whitespace() && !quoted {
                break;
            } else if c.is_control() {
                return Err("Invalid control character");
            } else {
                word.push(c);
            }
        }
        if quoted {
            return Err("Unclosed quotation mark");
        }
        if !word.is_empty() {
            args.push(word);
        }
    }
    Ok(args)
}

pub fn name(input: &str) -> Result<&str> {
    let name = input.strip_prefix('\\').unwrap_or(input);
    if name.len() > 160
        || name.split('\\').any(|part| {
            part.is_empty()
                || part.ends_with([' ', '.'])
                || part.contains(['/', ':', '*', '?', '"', '<', '>', '|'])
        })
        || name.chars().any(char::is_control)
    {
        return Err("Invalid task name");
    }
    Ok(name)
}

// Only Windows executables below C: can be passed to SYS_WXE_SPAWN.
// The action's argument tail is never interpreted by a native shell.
pub fn action(line: &str) -> Result<(&str, &str)> {
    let pair = if let Some(q) = line.strip_prefix('"') {
        q.split_once('"').ok_or("Missing executable quote")?
    } else {
        line.split_once(char::is_whitespace).unwrap_or((line, ""))
    };
    let path = pair
        .0
        .strip_prefix("C:\\")
        .or_else(|| pair.0.strip_prefix("c:\\"))
        .ok_or("Use an absolute Windows executable path")?;
    name(path)?;
    if !path.to_ascii_lowercase().ends_with(".exe")
        || path.starts_with('\\')
        || line.len() > 240
        || line.chars().any(char::is_control)
    {
        return Err("Invalid executable or arguments");
    }
    Ok((path, pair.1.trim_start()))
}

pub fn minutes(buf: [u8; 8]) -> Result<u64> {
    let year = u16::from_le_bytes([buf[0], buf[1]]) as u64;
    let [_, _, m, d, h, min, ..] = buf;
    let max_day = match m {
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&m)
        || !(1..=max_day).contains(&d)
        || h > 23
        || min > 59
    {
        return Err("Invalid system time");
    }
    // March-based Gregorian year. Only differences and time of day matter.
    let y = year - (m <= 2) as u64;
    let month = (m as u64 + 9) % 12;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (153 * month + 2) / 5 + d as u64 - 1;
    Ok(days * 1440 + h as u64 * 60 + min as u64)
}

pub fn trigger(sc: &str, mo: Option<&str>, st: Option<&str>, now: u64) -> Result<(u64, u64)> {
    let interval = match sc.to_ascii_lowercase().as_str() {
        "minute" => 1,
        "hourly" => 60,
        "daily" => 1440,
        "once" if mo.is_none() && st.is_some() => 0,
        _ => return Err("Use MINUTE, HOURLY, DAILY or ONCE with /ST"),
    };
    let factor = mo
        .unwrap_or("1")
        .parse::<u64>()
        .map_err(|_| "Invalid /MO")?;
    if !(1..=999).contains(&factor) {
        return Err("Invalid /MO");
    }
    let start = if let Some(time) = st {
        let (h, m) = time.split_once(':').ok_or("Use HH:MM")?;
        let hour = h.parse::<u64>().map_err(|_| "Invalid hour")?;
        let minute = m.parse::<u64>().map_err(|_| "Invalid minute")?;
        if hour > 23 || minute > 59 {
            return Err("Invalid start time");
        }
        now / 1440 * 1440 + hour * 60 + minute
    } else {
        now
    };
    Ok((start, interval * factor))
}

pub fn due(start: u64, period: u64, now: u64, last: Option<u64>) -> bool {
    now >= start
        && last.is_none_or(|t| t < now)
        && (now == start || (period != 0 && (now - start) % period == 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_names() {
        let v =
            words(r#"/change /tn "\Microsoft\Office\Office Automatic Updates" /enable"#).unwrap();
        assert_eq!(v.len(), 4);
        assert_eq!(
            name(&v[2]).unwrap(),
            r"Microsoft\Office\Office Automatic Updates"
        );
        for bad in ["", "..", "a/b", r"a\..\x", r"a\\b"] {
            assert!(name(bad).is_err());
        }
    }
    #[test]
    fn quoted_action() {
        let v = words(r#"/tr "\"C:\Program Files\Test.exe\" /q \"a b\"""#).unwrap();
        assert_eq!(
            action(&v[1]).unwrap(),
            (r"Program Files\Test.exe", r#"/q "a b""#)
        );
        for bad in ["/System/bin/sh", r"C:\..\x.exe", r"C:\a.cmd", r"C:\a/b.exe"] {
            assert!(action(bad).is_err());
        }
    }
    #[test]
    fn calendar() {
        let a = minutes([232, 7, 2, 28, 23, 59, 0, 0]).unwrap();
        let b = minutes([232, 7, 3, 1, 0, 0, 0, 0]).unwrap();
        assert_eq!(b - a, 1441);
        assert!(minutes([232, 7, 2, 29, 0, 0, 0, 0]).is_ok());
        assert!(minutes([233, 7, 2, 29, 0, 0, 0, 0]).is_err());
        assert!(minutes([232, 7, 4, 31, 0, 0, 0, 0]).is_err());
        assert_eq!(trigger("DAILY", None, Some("00:00"), b), Ok((b, 1440)));
        assert!(trigger("once", None, None, b).is_err());
        assert!(trigger("minute", Some("0"), None, b).is_err());
    }
    #[test]
    fn repetition() {
        assert!(due(4, 3, 7, None));
        assert!(!due(4, 3, 7, Some(7)));
        assert!(!due(4, 3, 6, None));
        assert!(!due(4, 0, 5, None));
        assert!(due(4, 0, 4, None));
    }
}
