//! Says once that the screen works without graphics acceleration: because its
//! driver gave up at the start, which Settings tells at the first sign-in, or
//! because the card failed later.
use alloc::format;
use anyos_std::{i18n::t, sys};
use libanyui_client as ui;

/// The card this user knows about for each of the two reasons. Settings writes
/// the first one too.
const NOT_STARTED: &str = "graphics_notice";
const LOST: &str = "graphics_lost";

pub fn check() {
    for card in sys::pci_devices().unwrap_or_default() {
        let (note, title) = if card.graphics_stopped() {
            (NOT_STARTED, "Graphics acceleration did not start")
        } else if card.acceleration_lost {
            (LOST, "Graphics acceleration is off")
        } else {
            continue;
        };
        let id = format!("{:04X}:{:04X}", card.vendor, card.product);
        let profile = libconf_schema::profile("desktop");
        // Without a note it would come again and again.
        if profile.read_string(note).as_deref() != Some(id.as_str())
            && profile.write_string(note, &id).is_ok()
        {
            ui::show_notification(t(title), t("Your screen works without it."), None, 8000);
        }
    }
}
