//! Says once that the screen works without graphics acceleration: because its
//! driver gave up at the start, which Settings tells at the first sign-in, or
//! because the card failed later. Opens the question whether the driver of a
//! manufacturer may start.
use alloc::{format, string::String};
use anyos_std::{fs, i18n::t, process, sys};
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

/// The drivers that this user put off, with `;` between them, see `graphics_driver` in Settings.
const LATER: &str = "graphics_later";

/// Settings decides whether there is something to ask. Here only what is cheap
/// is looked at, once in a while and for each package once in a session.
pub fn ask(asked: &mut String) {
    for card in sys::pci_devices().unwrap_or_default().iter().filter(|c| c.class[0] == 3) {
        let file = format!("/System/Drivers/nt/{:04x}-{:04x}/install.conf", card.vendor, card.product);
        let Ok(text) = fs::read_to_string(&file) else { continue };
        if !text.lines().any(|line| line == "class=display") {
            continue;
        }
        let version = text.lines().find_map(|line| line.strip_prefix("version=")).unwrap_or("");
        let note = format!("{:04X}:{:04X} {version}", card.vendor, card.product);
        let later = libconf_schema::profile("desktop").read_string(LATER);
        if [asked.as_str(), later.as_deref().unwrap_or("")].iter().any(|all| all.split(';').any(|n| n == note)) {
            continue;
        }
        asked.push_str(&note);
        asked.push(';');
        let window = process::spawn("/Applications/Settings.app/Settings", "Settings --graphics-driver");
        if window != 0 && window != u32::MAX {
            process::detach(window);
        }
        return;
    }
}
