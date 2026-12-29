// SPDX-License-Identifier: MIT
//! Calendar comparisons use local civil days, including across clock changes.
pub(super) fn label(day: i64, today: i64) -> Option<&'static str> {
    let weekday = (day + 3).rem_euclid(7) as usize; // 1970-01-01 was Thursday
    if day == today - 1 {
        Some("Yesterday")
    } else if day < today && day >= today - (today + 3).rem_euclid(7) {
        Some(["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][weekday])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yesterday_precedes_week_boundary_and_older_dates_stay_absolute() {
        assert_eq!(label(3, 4), Some("Yesterday"));
        assert_eq!(label(4, 6), Some("Monday"));
        assert_eq!(label(3, 6), None);
        assert_eq!(label(-3, 0), Some("Monday"));
        assert_eq!(label(7, 6), None);
    }
}
