//! Credentials are persisted only in the system keyring after a successful
//! association. They never enter the config registry, shell history or IPC
//! arguments.
#![no_std]

#[cfg(not(netmon_test_radio))]
mod radio {
    pub use anyos_std::{net::*, wifi_trial::on_offer};
}
#[cfg(netmon_test_radio)]
mod radio;
pub use anyos_std::wifi_trial::State as Trial;
pub use radio::{wifi_available, wifi_supports};

use anyos_std::{
    net::{BssInfo, WifiRefusal, WifiSecurity, WifiState, WifiStatus},
    String, Vec,
};

pub fn name(bss: &BssInfo) -> &[u8] {
    &bss.ssid[..bss.ssid_len]
}
pub fn same(a: &BssInfo, b: &BssInfo) -> bool {
    name(a) == name(b) && a.security == b.security
}

#[derive(Default)]
pub struct Secret {
    bytes: Vec<u8>,
}
impl Secret {
    pub fn new() -> Self {
        Self {
            bytes: Vec::with_capacity(64),
        }
    }
    pub fn value(&self) -> &[u8] {
        &self.bytes
    }
    fn from_bytes(bytes: Vec<u8>) -> Self { Self { bytes } }
    pub fn push(&mut self, ch: char) {
        if !ch.is_control() && self.bytes.len() + ch.len_utf8() <= 64 {
            self.bytes
                .extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
    pub fn backspace(&mut self) {
        while let Some(last) = self.bytes.last_mut() {
            let leading = *last & 0xc0 != 0x80;
            unsafe {
                core::ptr::write_volatile(last, 0);
            }
            self.bytes.pop();
            if leading {
                break;
            }
        }
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe {
                core::ptr::write_volatile(byte, 0);
            }
        }
    }
}

const WPA2_HELPS: &str = "Not supported yet. Set the router to WPA2 or WPA2/WPA3.";

/// Why this adapter cannot join such a network, and what helps
pub fn unsupported(security: WifiSecurity) -> &'static str {
    match security {
        s if s.personal() => WPA2_HELPS,
        WifiSecurity::WpaEnterprise | WifiSecurity::Wpa2Enterprise | WifiSecurity::Wpa3Enterprise => {
            "Networks that ask for a user name are not supported yet."
        }
        _ => "The protection of this network is not supported yet.",
    }
}

/// Why the last attempt failed and what helps, for the user
fn refusal() -> &'static str {
    match radio::wifi_refusal() {
        Some(WifiRefusal::Password) => "The password does not fit this network.",
        Some(WifiRefusal::Handshake) => "Not connected. Check the password.",
        Some(WifiRefusal::Interrupted) => "The sign-in did not finish. Try again.",
        // Also a list of allowed devices, or too many of them
        Some(WifiRefusal::Association) => "No answer or refused. Move closer or check the router.",
        Some(WifiRefusal::Name | WifiRefusal::Protection) => {
            "The network has changed. Search again."
        }
        Some(WifiRefusal::Unsupported) => WPA2_HELPS,
        None => "Unable to join this network",
    }
}
/// Typing it again only helps then.
fn password_to_blame() -> bool {
    matches!(
        radio::wifi_refusal(),
        None | Some(WifiRefusal::Password | WifiRefusal::Handshake)
    )
}

struct Profile {
    ap: BssInfo,
    key: Secret,
}

pub enum View {
    List,
    Prompt {
        ap: BssInfo,
        key: Secret,
        remember: bool,
    },
    Details(BssInfo),
}

pub struct Wireless<const ROWS: usize> {
    pub enabled: bool,
    pub detected: bool,
    pub available: bool,
    /// No driver runs the card, but anyOS has one of its own: where the card
    /// is, and what is planned for it
    pub offer: Option<([u8; 3], Trial)>,
    pub status: WifiStatus,
    pub networks: Vec<BssInfo>,
    pub view: View,
    pub message: &'static str,
    pub offset: usize,
    /// Keep typed passwords only in memory until `keep`: nobody has signed in.
    pub hold: bool,
    known: Vec<Profile>,
    /// Networks without a saved password, so nobody asks for them twice
    strange: Vec<BssInfo>,
    /// The network being joined with a typed password, and whether to keep it
    pending: Option<(Profile, bool)>,
    auto: bool,
    last_scan: Option<u32>,
    last_attempt: Option<u32>,
}

impl<const ROWS: usize> Wireless<ROWS> {
    pub fn new() -> Self {
        let available = radio::wifi_available();
        let mut wifi = Self {
            enabled: true,
            detected: available || radio::wifi_detected(),
            available,
            offer: None,
            status: radio::wifi_status(),
            networks: Vec::new(),
            view: View::List,
            message: "",
            offset: 0,
            hold: false,
            known: Vec::new(),
            strange: Vec::new(),
            pending: None,
            auto: true,
            last_scan: None,
            last_attempt: None,
        };
        if available && wifi.status.connected {
            wifi.refresh_list();
        }
        wifi
    }

    pub fn known(&self, ap: &BssInfo) -> bool {
        self.known.iter().any(|p| same(&p.ap, ap))
    }

    pub fn current(&self, ap: &BssInfo) -> bool {
        self.status.connected
            && ap.bssid == self.status.bssid
            && name(ap) == &self.status.ssid[..self.status.ssid_len]
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.status.state,
            WifiState::Associating | WifiState::Authenticating
        )
    }

    pub fn scan(&mut self, now: u32) {
        if self.available
            && self.enabled
            && self.status.state == WifiState::Disconnected
            && !self.busy()
        {
            self.last_scan = Some(now);
            if radio::wifi_scan() {
                self.status.state = WifiState::Scanning;
            }
        }
    }

    pub fn toggle(&mut self, now: u32) {
        if !self.available {
            return;
        }
        self.enabled = !self.enabled;
        self.cancel();
        if self.enabled {
            self.auto = true;
            self.last_attempt = None;
            self.scan(now);
        } else {
            self.disconnect();
            self.networks.clear();
        }
    }

    pub fn disconnect(&mut self) {
        self.auto = false;
        self.pending = None;
        radio::wifi_disconnect();
        self.status = radio::wifi_status();
        self.cancel();
    }

    pub fn forget(&mut self, ap: &BssInfo) {
        if libkeyring::Keyring::connect().and_then(|mut k| k.delete(&profile_name(ap))).is_err() {
            self.message = "The saved password could not be removed, so nothing was changed. Try again.";
            return;
        }
        self.known.retain(|p| !same(&p.ap, ap));
        if self.current(ap) {
            self.disconnect();
        }
        self.cancel();
    }

    pub fn cancel(&mut self) {
        self.view = View::List;
        self.message = "";
    }

    pub fn select(&mut self, index: usize) {
        let Some(ap) = self.networks.get(index).cloned() else {
            return;
        };
        if self.busy() || self.status.state == WifiState::Scanning {
            return;
        }
        self.message = "";
        self.view = if !self.current(&ap)
            && !self.known(&ap)
            && ap.security.personal()
            && radio::wifi_supports(ap.security)
            && !name(&ap).is_empty()
        {
            View::Prompt {
                ap,
                key: Secret::new(),
                remember: true,
            }
        } else {
            View::Details(ap)
        };
    }

    fn join_known(&mut self, ap: &BssInfo, now: u32) -> bool {
        let Some(p) = self.known.iter().find(|p| same(&p.ap, ap)) else {
            return false;
        };
        self.last_attempt = Some(now);
        if !radio::wifi_join_saved(ap, p.key.value()) {
            return false;
        }
        self.status = radio::wifi_status();
        self.auto = true;
        self.cancel();
        true
    }

    pub fn submit(&mut self, now: u32) {
        let ap = match &self.view {
            View::Prompt { ap, .. } | View::Details(ap) => ap.clone(),
            _ => return,
        };
        if self.current(&ap) {
            self.disconnect();
            return;
        }
        if !self.available
            || !self.enabled
            || !radio::wifi_supports(ap.security)
            || name(&ap).is_empty()
        {
            return;
        }
        if let View::Prompt { key, .. } = &self.view {
            if !ap.security.accepts(key.value()) {
                self.message = "The password has at least 8 characters.";
                return;
            }
        }
        if self.status.connected {
            radio::wifi_disconnect();
            self.status = radio::wifi_status();
        }
        if matches!(self.view, View::Details(_)) && self.known(&ap) {
            if !self.join_known(&ap, now) {
                self.message = refusal();
            }
            return;
        }
        let key = match &self.view {
            View::Prompt { key, .. } => key.value(),
            _ => &[],
        };
        if !radio::wifi_join(&ap, key) {
            self.message = refusal();
            return;
        }
        self.auto = true;
        self.last_attempt = Some(now);
        if let View::Prompt { ap, key, remember } = core::mem::replace(&mut self.view, View::List)
        {
            self.pending = Some((Profile { ap, key }, remember));
        }
        self.message = "";
        self.status = radio::wifi_status();
        self.settle();
    }

    /// Store the passwords that were held back, for the user of this process.
    pub fn keep(&mut self) {
        self.hold = false;
        self.known.iter().for_each(save);
    }

    fn settle(&mut self) {
        if self.busy() {
            return;
        }
        if let Some((profile, remember)) = self.pending.take() {
            if !self.current(&profile.ap) {
                self.message = refusal();
                let again = radio::wifi_refusal() == Some(WifiRefusal::Interrupted);
                if again && profile.ap.security.personal() {
                    // The password may be right, so nobody has to type it again.
                    self.view = View::Prompt { ap: profile.ap, key: profile.key, remember };
                } else if profile.ap.security.personal() && password_to_blame() {
                    self.view = View::Prompt { ap: profile.ap, key: Secret::new(), remember };
                }
            } else if remember {
                self.last_attempt = None;
                if !self.hold {
                    save(&profile);
                }
                self.known.retain(|p| !same(&p.ap, &profile.ap));
                self.strange.retain(|b| !same(b, &profile.ap));
                if self.known.len() >= 32 {
                    self.known.remove(0);
                }
                self.known.push(profile);
            }
        }
    }

    /// Sort by signal again the next time. For when nobody looks.
    pub fn reorder(&mut self) {
        self.networks.sort_by_key(|ap| core::cmp::Reverse(ap.rssi));
    }

    fn refresh_list(&mut self) {
        let mut results = radio::wifi_scan_results(128);
        if self.status.connected {
            // The guided start may have joined it and store the password now.
            let now = &self.status.ssid[..self.status.ssid_len];
            self.strange.retain(|b| name(b) != now);
        }
        if let Ok(mut keyring) = libkeyring::Keyring::connect() {
            for ap in &results {
                if !ap.security.personal() || self.known(ap) || self.strange.iter().any(|b| same(b, ap)) {
                    continue;
                }
                match keyring.load(&profile_name(ap)) {
                    Ok(bytes) if ap.security.accepts(&bytes) => {
                        self.known.push(Profile { ap: ap.clone(), key: Secret::from_bytes(bytes) });
                    }
                    Ok(_) | Err(libkeyring::Error::NotFound | libkeyring::Error::Damaged) if self.current(ap) => {}
                    Ok(_) | Err(libkeyring::Error::NotFound | libkeyring::Error::Damaged) => {
                        if self.strange.len() >= 256 {
                            self.strange.remove(0);
                        }
                        self.strange.push(ap.clone());
                    }
                    // Ask again after the next scan. One that cannot be read
                    // must not hide the others.
                    Err(libkeyring::Error::Failed) => {}
                    Err(_) => break,
                }
            }
        }
        results.sort_by_key(|ap| {
            (
                !self.current(ap),
                !self.known(ap),
                // Rows must not move under the pointer.
                self.networks.iter().position(|old| same(old, ap)).unwrap_or(usize::MAX),
                core::cmp::Reverse(ap.rssi),
            )
        });
        self.networks.clear();
        for ap in results {
            if !self.networks.iter().any(|b| same(&ap, b)) {
                self.networks.push(ap);
            }
        }
        self.offset = self
            .offset
            .min(self.networks.len().saturating_sub(ROWS));
    }

    pub fn poll(&mut self, now: u32, open: bool) -> bool {
        let available = radio::wifi_available();
        let mut changed = available != self.available;
        self.available = available;
        let old = self.status.state;
        let previous = self.status.bssid;
        self.status = radio::wifi_status();
        changed |= old != self.status.state || previous != self.status.bssid;
        if !available {
            if changed || open {
                let detected = radio::wifi_detected();
                changed |= detected != self.detected;
                self.detected = detected;
                // Asking reads the disk, so only while somebody looks.
                let offer = if open && detected { radio::on_offer() } else { None };
                changed |= offer != self.offer;
                self.offer = offer;
            }
            self.cancel();
            self.last_scan = None;
            self.pending = None;
            self.networks.clear();
            return changed;
        }
        self.detected = true;
        self.offer = None;
        if !self.enabled {
            return changed;
        }
        self.settle();
        if self.status.connected {
            // Back off only for failed attempts. A confirmed link that
            // subsequently disappears can be restored on the next scan.
            self.last_attempt = None;
        }
        if old == WifiState::Connected && self.status.state == WifiState::Disconnected && self.auto
        {
            self.last_scan = None;
        }
        if matches!(old, WifiState::Authenticating | WifiState::Associating)
            && self.status.state == WifiState::Disconnected
            && self.message.is_empty()
        {
            self.message = refusal();
        }
        if old == WifiState::Scanning && self.status.state == WifiState::Disconnected
            || self.status.connected && changed
        {
            self.refresh_list();
        }
        if self.status.state == WifiState::Disconnected && matches!(self.view, View::List) {
            if self.auto
                && self
                    .last_attempt
                    .is_none_or(|t| now.wrapping_sub(t) >= 30000)
                && old == WifiState::Scanning
            {
                if let Some(ap) = self
                    .networks
                    .iter()
                    .find(|ap| {
                        self.known(ap)
                            && ap.security != WifiSecurity::Open
                            && radio::wifi_supports(ap.security)
                    })
                    .cloned()
                {
                    if self.join_known(&ap, now) {
                        return true;
                    }
                }
            }
            // The keyring is queried by observed SSID. When the machine
            // boots away from home, no local profile is known until a
            // later scan sees it. Keep probing even with the tray closed.
            let interval = if open || !self.known.is_empty() { 15_000 } else { 30_000 };
            if (open || self.auto)
                && self.last_scan.is_none_or(|t| now.wrapping_sub(t) >= interval)
            {
                self.scan(now);
                changed = true;
            }
        }
        changed
    }
}

fn save(profile: &Profile) {
    if let Ok(mut keyring) = libkeyring::Keyring::connect() {
        let _ = keyring.store(&profile_name(&profile.ap), profile.key.value());
    }
}

fn profile_name(ap: &BssInfo) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::from("wifi/");
    out.push(HEX[(ap.security as u8 >> 4) as usize] as char);
    out.push(HEX[(ap.security as u8 & 15) as usize] as char);
    out.push('/');
    for &byte in name(ap) {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
    out
}
