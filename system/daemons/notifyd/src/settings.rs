//! Tell the user when confd had to replace damaged settings.
use alloc::string::String;
use anyos_std::{fs, i18n::t};

/// confd leaves here what it used instead. The file is gone after a restart.
const NOTICE: &str = "/tmp/.settings-restored";

/// Title and text of the message
pub fn restored() -> Option<(&'static str, String)> {
    let used = fs::read_to_string(NOTICE).ok()?;
    let text = if used == "copy" {
        t("anyOS uses a copy from an earlier start.")
    } else {
        t("anyOS uses the default settings.")
    };
    Some(("The settings were damaged", String::from(text)))
}
