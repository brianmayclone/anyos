//! The date of a message for people to read, in their time zone and language.
use crate::mail::rfc2822;
use alloc::string::String;
use anyos_std::{i18n, timezone};

/// `24.12.2026 08:15`. Text that is not a date stays as it is.
pub(crate) fn shown(stored: &str) -> String {
    let time = match rfc2822::moment(stored) {
        Some(moment) => timezone::local(moment),
        None => match rfc2822::epoch_secs(stored) {
            Some(seconds) => timezone::DateTime::from_seconds(seconds),
            None => return stored.into(),
        },
    };
    i18n::date_time(&time)
}
