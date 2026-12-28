//! Tells the user once after signing in that the keyring cannot read its key.
//! Without that, passwords would only seem to be missing everywhere. It is
//! here because every session has this program, and it uses the keyring anyway.
use anyos_std::{i18n::t, ui::window};

/// The keyring starts at about the same time, and the disk may work later.
const PAUSE_MS: u32 = 15_000;

pub struct Notice {
    since: u32,
    done: bool,
}

impl Notice {
    pub fn new(now: u32) -> Self {
        Notice { since: now, done: false }
    }

    pub fn poll(&mut self, now: u32) {
        if self.done || now.wrapping_sub(self.since) < PAUSE_MS {
            return;
        }
        self.since = now;
        match libkeyring::Keyring::connect().and_then(|mut keyring| keyring.state()) {
            Ok(()) => self.done = true,
            Err(libkeyring::Error::Failed) => {
                self.done = true;
                window::show_notification(
                    t("Saved passwords are not available"),
                    t("Nothing was deleted. Restart the computer."),
                    12_000,
                );
            }
            Err(_) => {}
        }
    }
}
