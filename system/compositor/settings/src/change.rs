//! Changes one setting of the computer as root, see `ui::admin`.
use alloc::{format, string::String};
use libanyui_client as ui;

/// `done` gets a text for the user if nothing changed. It is in English, for `t`.
pub fn apply(args: &str, done: impl FnOnce(Result<(), String>) + 'static) {
    ui::admin::run("/System/bin/settingsctl", &format!("settingsctl {args}"), done);
}
