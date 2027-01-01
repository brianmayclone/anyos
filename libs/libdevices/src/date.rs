//! The date of a driver package, which its INF file writes as month/day/year.
use alloc::string::String;
use anyos_std::{i18n, timezone::DateTime};

/// Year, month and day
fn parts(date: &str) -> Option<(u32, u32, u32)> {
    let mut all = date.split('/').map(|p| p.trim().parse::<u32>().ok());
    let (month, day, year) = (all.next()??, all.next()??, all.next()??);
    let real = (1..=12).contains(&month) && (1..=31).contains(&day) && (1..=9999).contains(&year);
    (real && all.next().is_none()).then_some((year, month, day))
}

/// A number that grows with time, zero without a real date
pub(crate) fn number(date: &str) -> u32 {
    parts(date).map_or(0, |(year, month, day)| year * 10_000 + month * 100 + day)
}

/// As the language of the user writes it. What is no date stays as it is.
pub fn shown(date: &str) -> String {
    let Some((year, month, day)) = parts(date) else { return date.into() };
    i18n::date(&DateTime { year: year as i32, month, day, hour: 0, minute: 0, second: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_real_dates() {
        assert_eq!(parts("11/20/2026"), Some((2026, 11, 20)));
        assert_eq!(parts(" 1/ 2/2027"), Some((2027, 1, 2)));
        for wrong in ["", "20/11/2026", "11/20", "11/20/2026/1", "a/b/c", "0/1/2026", "1/1/99999"] {
            assert_eq!(parts(wrong), None, "{wrong}");
        }
        assert!(number("01/02/2027") > number("12/31/2026") && number("") == 0);
    }
}
