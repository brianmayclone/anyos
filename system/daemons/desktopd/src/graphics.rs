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

/// What was asked in this session
#[derive(Default)]
pub struct Asked {
    /// Cards with their place and version, with `;` between them
    cards: String,
    /// The question that may still be on the screen, 0 for none
    window: u32,
}
/// Settings decides whether there is something to ask. Here only what is cheap
/// is looked at, once in a while and for each card once in a session. Two cards
/// are asked about one after the other.
pub fn ask(asked: &mut Asked) {
    if asked.window != 0 && process::try_waitpid(asked.window) == process::STILL_RUNNING {
        return;
    }
    asked.window = 0;
    for card in sys::pci_devices().unwrap_or_default().iter().filter(|c| c.class[0] == 3) {
        let file = format!("/System/Drivers/nt/{:04x}-{:04x}/install.conf", card.vendor, card.product);
        let Ok(text) = fs::read_to_string(&file) else { continue };
        if !text.lines().any(|line| line == "class=display") {
            continue;
        }
        let version = text.lines().find_map(|line| line.strip_prefix("version=")).unwrap_or("");
        let note = format!("{:04X}:{:04X} {version}", card.vendor, card.product);
        let later = libconf_schema::profile("desktop").read_string(LATER);
        let place = format!("{:02x}:{:02x}.{}", card.bus, card.device, card.function);
        let own = format!("{place} {note}");
        let has = |all: &str, what: &str| all.split(';').any(|n| n == what);
        if has(&asked.cards, &own) || has(later.as_deref().unwrap_or(""), &note) {
            continue;
        }
        asked.cards.push_str(&own);
        asked.cards.push(';');
        let window =
            process::spawn("/Applications/Settings.app/Settings", &format!("Settings --graphics-question {place}"));
        if window != u32::MAX {
            asked.window = window;
        }
        return;
    }
}
