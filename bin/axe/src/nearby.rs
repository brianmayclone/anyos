//! Wireless networks for an app. Their names tell where a computer is, so the
//! user is asked first. The app is untrusted and gets nothing before that.
use anyos_std::i18n::t;
use anyos_std::net::{self, WifiState};
use anyos_std::{sys, Vec};
use libanyui_client as ui;

/// A driver that never finishes a search does not keep the app waiting.
const LIMIT_MS: u32 = 15_000;

/// State of an answer, as in protocol.h.
pub const NO_ADAPTER: i32 = 0;
pub const REFUSED: i32 = 1;
pub const ALLOWED: i32 = 2;
/// Entries follow: those of `net::wifi_scan_results`, as the kernel packs them.
pub const FOUND: i32 = 3;

#[derive(Clone, Copy, Default, PartialEq)]
enum Consent {
    #[default]
    Unknown,
    Asking,
    No,
    Yes,
}

#[derive(Default)]
pub struct Nearby {
    consent: Consent,
    /// The app waits for the word of the user.
    waiting: bool,
    /// Since when a search runs.
    search: Option<u32>,
}

impl Nearby {
    /// The app wants to know about networks. True if the user has to be asked.
    pub fn ask(&mut self) -> bool {
        self.waiting = true;
        let first = self.consent == Consent::Unknown && net::wifi_available();
        if first {
            self.consent = Consent::Asking;
        }
        first
    }

    pub fn answer(&mut self, yes: bool) {
        self.consent = if yes { Consent::Yes } else { Consent::No };
    }

    pub fn search(&mut self) {
        if self.consent == Consent::Yes && self.search.is_none() {
            // Refused while connected. What the last search found is still there.
            net::wifi_scan();
            self.search = Some(sys::uptime_ms());
        }
    }

    /// Called again and again. What the app has to be told, if anything.
    pub fn poll(&mut self) -> Option<(i32, Vec<u8>)> {
        if self.waiting && self.consent != Consent::Asking {
            self.waiting = false;
            let state = match self.consent {
                Consent::Yes => ALLOWED,
                Consent::No => REFUSED,
                _ => NO_ADAPTER,
            };
            return Some((state, Vec::new()));
        }
        let since = self.search?;
        if net::wifi_state() == WifiState::Scanning && sys::uptime_ms().wrapping_sub(since) < LIMIT_MS {
            return None;
        }
        self.search = None;
        let status = net::wifi_status();
        let mut list = Vec::new();
        for network in net::wifi_scan_results(128) {
            let start = list.len();
            list.extend_from_slice(&network.bssid);
            list.extend_from_slice(&network.ssid);
            list.extend_from_slice(&[network.ssid_len as u8, network.channel, network.rssi as u8, network.security as u8]);
            list.push((status.connected && status.bssid == network.bssid) as u8);
            list.resize(start + 48, 0);
        }
        Some((FOUND, list))
    }
}

/// `answer` runs once, also if the user only closes the question.
pub fn question(name: &str, answer: impl FnMut(bool) + 'static) {
    ui::MessageBox::ask(
        &t("Show nearby Wi-Fi networks to {}?").replace("{}", &name.chars().take(18).collect::<anyos_std::String>()),
        t("The names of the networks can reveal where you are."),
        t("Allow Once"),
        t("Don't Allow"),
        answer,
    );
}
