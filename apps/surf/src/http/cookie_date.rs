//! Reading the date in the `Expires` attribute of cookies.
//!
//! Servers write it in many ways, so RFC 6265, section 5.1.1 collects the
//! parts wherever they stand. Used by Surf and by surf-host.

/// Seconds since 1970. Dates before that count as 1970, dates that do not fit
/// as the last one that does.
pub(crate) fn parse(text: &str) -> Option<u32> {
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    let delimiter = |c: char| matches!(c, '\t' | ' '..='/' | ';'..='@' | '['..='`' | '{'..='~');
    for token in text.split(delimiter).filter(|t| !t.is_empty()) {
        if time.is_none() {
            time = clock(token);
            if time.is_some() {
                continue;
            }
        }
        if day.is_none() {
            day = number(token, 1, 2);
            if day.is_some() {
                continue;
            }
        }
        if month.is_none() {
            month = token.get(..3).and_then(|t| MONTHS.iter().position(|m| t.eq_ignore_ascii_case(m)));
            if month.is_some() {
                continue;
            }
        }
        if year.is_none() {
            year = number(token, 2, 4);
        }
    }
    let ((hour, minute, second), day, month) = (time?, day?, month? as u32 + 1);
    let year = match year? {
        y @ 70..=99 => y + 1900,
        y @ 0..=69 => y + 2000,
        y => y,
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if year < 1601 || !(1..=last).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = i64::from(days_from_civil(year as i32, month as i32, day as i32));
    let seconds = days * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    Some(seconds.clamp(0, i64::from(u32::MAX)) as u32)
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// The leading digits of `token`, if there are as many as allowed.
fn number(token: &str, least: usize, most: usize) -> Option<u32> {
    let digits = token.bytes().take_while(u8::is_ascii_digit).count();
    (least..=most).contains(&digits).then(|| token[..digits].parse().ok())?
}

fn clock(token: &str) -> Option<(u32, u32, u32)> {
    let mut parts = token.splitn(3, ':');
    let (hour, minute, second) = (parts.next()?, parts.next()?, parts.next()?);
    let whole = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| number(t, 1, 2))?;
    Some((whole(hour)?, whole(minute)?, number(second, 1, 2)?))
}

/// Days between 1970-01-01 and a date of the Gregorian calendar.
fn days_from_civil(year: i32, month: i32, day: i32) -> i32 {
    let y = year - i32::from(month <= 2);
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn all_usual_spellings_are_understood() {
        for text in [
            "Sun, 06 Nov 1994 08:49:37 GMT",
            "Sunday, 06-Nov-94 08:49:37 GMT",
            "Sun Nov  6 08:49:37 1994",
            "Sun, 6-Nov-1994 8:49:37 GMT",
            "Mon, 06 nov 1994 08:49:37 UTC",
        ] {
            assert_eq!(parse(text), Some(784_111_777), "{text}");
        }
        assert_eq!(parse("Thu, 01-Jan-1970 00:00:00 GMT"), Some(0));
        assert_eq!(parse("Thu, 01 Jan 1970 00:00:01 GMT"), Some(1));
        assert_eq!(parse("Wed, 31 Dec 1969 23:59:59 GMT"), Some(0));
        assert_eq!(parse("Fri, 31 Dec 9999 23:59:59 GMT"), Some(u32::MAX));
        assert_eq!(parse("Tue, 29 Feb 2028 00:00:00 GMT"), Some(1_835_395_200));
    }

    #[test]
    fn what_is_no_date_is_ignored() {
        for text in ["", "0", "-1", "Session", "Mon, 29 Feb 2027 00:00:00 GMT", "Mon, 01 Jan 2027", "01 Foo 2027 00:00:00", "01 Jan 2027 24:00:00", "ä ö ü €€"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
