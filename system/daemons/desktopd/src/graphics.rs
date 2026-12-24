//! Says once that the graphics driver gave up. Settings does it at the first
//! sign-in; this is for a card that worked or had no driver at that time.
use alloc::format;
use anyos_std::{i18n::t, sys};
use libanyui_client as ui;

/// The card this user knows about. Settings writes it too.
const NOTED: &str = "graphics_notice";

pub fn check() {
    let Some(card) = sys::driver_targets().into_iter().find(|t| t.graphics_stopped) else { return };
    let id = format!("{:04X}:{:04X}", card.id[0], card.id[1]);
    let profile = libconf_schema::profile("desktop");
    if profile.read_string(NOTED).as_deref() == Some(id.as_str()) {
        return;
    }
    // Without a note it would come at every start.
    if profile.write_string(NOTED, &id).is_ok() {
        ui::show_notification(
            t("Graphics acceleration did not start"),
            t("Your screen works without it."),
            None,
            8000,
        );
    }
}
