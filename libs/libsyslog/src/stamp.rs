//! Local time of a message in seconds since the year 2000, as `logd` writes it.
use alloc::{format, string::String};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp(pub u32);

pub const DAY: u32 = 86_400;

/// Days from 2000-01-01. Counts years from March, so the leap day is last.
fn days(year: u32, month: u32, day: u32) -> u32 {
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 730_425
}

impl Stamp {
    pub fn new(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<Self> {
        if !(2000..2100).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        Some(Stamp(days(year, month, day) * DAY + hour * 3600 + minute * 60 + second))
    }

    /// `YYYY-MM-DD HH:MM:SS`. Also takes the `YYYY-MM-DD-HHMMSS` of file names.
    pub fn parse(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        let number = |from: usize, to: usize| {
            b.get(from..to)?.iter().try_fold(0u32, |n, c| c.is_ascii_digit().then(|| n * 10 + (c - b'0') as u32))
        };
        if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
            return None;
        }
        let (h, m, s) = match (b.len(), b.get(10)?, b.get(13)) {
            (19, b' ', Some(b':')) if b[16] == b':' => (11, 14, 17),
            (17, b'-', _) => (11, 13, 15),
            _ => return None,
        };
        Stamp::new(number(0, 4)?, number(5, 7)?, number(8, 10)?, number(h, h + 2)?, number(m, m + 2)?, number(s, s + 2)?)
    }

    /// Year, month, day, hour, minute, second.
    pub fn parts(self) -> [u32; 6] {
        let (rest, time) = (self.0 / DAY + 730_425, self.0 % DAY);
        let era = rest / 146_097;
        let doe = rest % 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = era * 400 + yoe + (month <= 2) as u32;
        [year, month, doy - (153 * mp + 2) / 5 + 1, time / 3600, time / 60 % 60, time % 60]
    }

    pub fn text(self) -> String {
        let [y, mo, d, h, mi, s] = self.parts();
        format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
    }

    pub fn day_start(self) -> Stamp {
        Stamp(self.0 / DAY * DAY)
    }

    pub fn minus(self, seconds: u32) -> Stamp {
        Stamp(self.0.saturating_sub(seconds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_survive_the_way_there_and_back() {
        for text in ["2000-01-01 00:00:00", "2000-02-29 12:00:00", "2000-03-01 00:00:01", "2026-12-31 23:59:59", "2027-01-01 00:00:00", "2028-02-29 08:30:15", "2099-12-31 00:00:00"] {
            assert_eq!(Stamp::parse(text).expect(text).text(), text);
        }
        assert_eq!(Stamp::parse("2000-01-01 00:00:00"), Some(Stamp(0)));
        assert_eq!(Stamp::parse("2027-01-01 00:00:00").unwrap().0 - Stamp::parse("2026-12-31 23:59:59").unwrap().0, 1);
        assert_eq!(Stamp::parse("2026-12-31-235959"), Stamp::parse("2026-12-31 23:59:59"));
    }

    #[test]
    fn nonsense_is_no_time() {
        for text in ["", "2026", "1999-12-31 00:00:00", "2026-13-01 00:00:00", "2026-00-01 00:00:00", "2026-12-31 24:00:00", "2026-12-31T00:00:00", "2026-1a-31 00:00:00", "ä026-12-31 00:00:00", "2026-12-31 00:00:000"] {
            assert_eq!(Stamp::parse(text), None, "{text}");
        }
    }
}
