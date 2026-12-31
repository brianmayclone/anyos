//! The date of a message for people to read, in their time zone and language.
use crate::mail::rfc2822;
use alloc::string::String;
use anyos_std::{i18n, timezone};

/// `24.12.2026 08:15`. Text that is not a date stays as it is.
pub(crate) fn shown(stored: &str) -> String {
    local_time(stored).map_or_else(|| stored.into(), |time| i18n::date_time(&time))
}

fn local_time(stored: &str) -> Option<timezone::DateTime> {
    Some(match rfc2822::moment(stored) {
        Some(moment) => timezone::local(moment),
        None => match rfc2822::epoch_secs(stored) {
            Some(seconds) => timezone::DateTime::from_seconds(seconds),
            None => return None,
        },
    })
}

pub(crate) fn today() -> i64 {
    timezone::now().seconds().div_euclid(86400)
}

pub(crate) fn short(stored: &str, today: i64) -> String {
    let Some(time) = local_time(stored) else {
        return stored.chars().filter(|c| !c.is_control()).take(10).collect();
    };
    let day = time.seconds().div_euclid(86400);
    if day == today {
        alloc::format!("{:02}:{:02}", time.hour, time.minute)
    } else if let Some(key) = crate::date_label::label(day, today) {
        i18n::t(key).into()
    } else if time.year == timezone::DateTime::from_seconds(today * 86400).year {
        i18n::day_and_month(&time)
    } else {
        i18n::date(&time)
    }
}
