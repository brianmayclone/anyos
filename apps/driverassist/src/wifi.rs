//! The person at this computer chooses a wireless network: because a driver
//! for Wi-Fi has to be tried, or because the visit has no connection. The names
//! of networks and the password stay here, and nothing is saved.
use alloc::{format, rc::Rc, string::String, vec::Vec};
use core::cell::{Cell, RefCell};

use anyos_std::{
    net::{BssInfo, WifiRefusal, WifiSecurity, WifiState},
    sys,
};
use libanyui_client as ui;
use libassist::message::Wireless;
use ui::{steps, theme};

use crate::{lock::Lock, state, t};

/// Without a radio of its own for tests, a virtual machine has none.
#[cfg(not(assist_test_radio))]
use anyos_std::net as radio;
#[cfg(assist_test_radio)]
#[path = "../../../tests/assist/radio.rs"]
mod radio;

const EDGE: i32 = 24;
const WIDE: u32 = steps::WIDTH - 2 * EDGE as u32;
const BUTTON: u32 = 116;
/// So that "connected" can be read.
const SHOWN_MS: u32 = 3000;

struct Asked {
    open: bool,
    result: Wireless,
}
static ASKED: Lock<Asked> = Lock::new(Asked { open: false, result: Wireless::Never });

/// All networks seen since the start. The adapter forgets them with the next
/// search, but a message about them can be sent later.
static NAMES: Lock<Vec<String>> = Lock::new(Vec::new());

/// What has to be removed from everything that is sent.
pub fn names() -> Vec<String> {
    NAMES.with(|n| n.clone())
}
fn remember(network: &BssInfo) {
    let name = String::from_utf8_lossy(&network.ssid[..network.ssid_len]).into_owned();
    NAMES.with(|n| {
        if !name.is_empty() && !n.contains(&name) {
            n.push(name);
        }
    });
}

pub fn available() -> bool {
    radio::wifi_available()
}
/// The developer wants to know whether it works.
pub fn ask() {
    ASKED.with(|a| *a = Asked { open: true, result: Wireless::Asked });
}
/// The person wants a connection for the visit.
pub fn choose() {
    ASKED.with(|a| a.open = true);
}
pub fn close() {
    ASKED.with(|a| a.open = false);
}
pub fn is_open() -> bool {
    ASKED.with(|a| a.open)
}
pub fn result() -> Wireless {
    ASKED.with(|a| a.result)
}
/// Counts only if the developer asked.
fn found(result: Wireless) {
    ASKED.with(|a| {
        if a.result != Wireless::Never {
            a.result = result;
        }
    });
}

fn name(network: &BssInfo) -> &str {
    core::str::from_utf8(&network.ssid[..network.ssid_len]).unwrap_or("")
}

/// Networks that can be joined with at most a password, the strongest first, and
/// whether one is missing because this adapter does not know its protection.
fn networks() -> (Vec<BssInfo>, bool) {
    let mut all = radio::wifi_scan_results(128);
    all.iter().for_each(remember);
    all.sort_by_key(|n| core::cmp::Reverse(n.rssi));
    let missing = all.iter().any(|n| n.security.personal() && !radio::wifi_supports(n.security));
    let mut out: Vec<BssInfo> = Vec::new();
    for network in all {
        let simple = network.security.personal() || network.security == WifiSecurity::Open;
        let text = name(&network);
        // The list separates its entries with this character.
        let good = !text.trim().is_empty() && !text.contains('|') && !text.chars().any(char::is_control);
        let twice = || out.iter().any(|o| o.security == network.security && name(o) == text);
        if network.channel != 0 && simple && good && radio::wifi_supports(network.security) && !twice() {
            out.push(network);
        }
    }
    (out, missing)
}

/// Overwrites the password in memory.
fn forget(secret: &mut [u8]) {
    for byte in secret {
        unsafe { core::ptr::write_volatile(byte, 0) }
    }
}

/// The page while it is shown.
#[derive(Clone)]
pub struct Form {
    list: ui::DropDown,
    key: ui::TextField,
    note: ui::Label,
    join: ui::Button,
    search: ui::Button,
    networks: Rc<RefCell<Vec<BssInfo>>>,
    last: Rc<Cell<Option<WifiState>>>,
    /// A network was chosen here, and when it was connected.
    tried: Rc<Cell<bool>>,
    since: Rc<Cell<Option<u32>>>,
}

fn button(view: &ui::View, text: &str, x: i32, y: i32) -> ui::Button {
    let button = ui::Button::new(text);
    button.set_size(BUTTON, 34);
    button.set_position(x, y);
    view.add(&button);
    button
}

/// Below the heading of the page.
pub fn show(view: &ui::View) -> Form {
    let c = theme::colors();
    let place = |n: i32| steps::WIDTH as i32 - EDGE - BUTTON as i32 - n * 126;
    let bottom = steps::HEIGHT as i32 - 54;

    let list = ui::DropDown::new(t("Choose a network", "Netzwerk auswählen"));
    list.set_position(EDGE, 112);
    list.set_size(WIDE - BUTTON - 10, 34);
    view.add(&list);
    let search = button(view, t("Search", "Suchen"), place(0), 112);
    let key = ui::TextField::new();
    key.set_position(EDGE, 158);
    key.set_size(WIDE, 34);
    key.set_password_mode(true);
    key.set_max_length(64);
    key.set_placeholder(t("Password", "Passwort"));
    key.set_enabled(false);
    view.add(&key);
    let note = steps::label(view, "", EDGE, 206, WIDE, 13, c.text_secondary);

    let join = button(view, t("Connect", "Verbinden"), place(0), bottom);
    join.set_color(c.accent);
    join.set_enabled(false);
    button(view, t("Not Now", "Nicht jetzt"), place(1), bottom).on_click(|_| {
        // A connection that failed stays the more useful answer.
        if result() != Wireless::Failed {
            found(Wireless::NotNow);
        }
        close();
    });
    button(view, t("End", "Beenden"), EDGE, bottom).on_click(|_| {
        close();
        state::end();
    });

    let form = Form { list, key, note, join, search, networks: Rc::default(), last: Rc::default(), tried: Rc::default(), since: Rc::default() };
    let f = form.clone();
    list.on_selection_changed(move |_| f.chosen());
    let f = form.clone();
    search.on_click(move |_| f.scan());
    let f = form.clone();
    join.on_click(move |_| f.connect());
    let f = form.clone();
    key.on_submit(move |_| f.connect());
    if radio::wifi_status().state == WifiState::Disconnected {
        form.scan();
    }
    form
}

impl Form {
    fn network(&self) -> Option<BssInfo> {
        let at = self.list.selected_index().checked_sub(1)?;
        self.networks.borrow().get(at as usize).cloned()
    }

    fn chosen(&self) {
        let network = self.network();
        let secret = network.as_ref().is_some_and(|n| n.security.personal());
        self.key.set_text("");
        self.key.set_enabled(secret);
        self.join.set_enabled(network.is_some());
        if secret {
            self.key.focus();
        }
        self.note.set_text(if network.is_some() && !secret {
            t("This network is open. Others can listen in.", "Dieses Netzwerk ist offen. Andere können mithören.")
        } else {
            ""
        });
    }

    fn enable(&self, on: bool) {
        self.search.set_enabled(on);
        self.list.set_enabled(on && !self.networks.borrow().is_empty());
        self.key.set_enabled(on && self.network().is_some_and(|n| n.security.personal()));
        self.join.set_enabled(on && self.network().is_some());
    }

    fn scan(&self) {
        if radio::wifi_scan() {
            self.last.set(Some(WifiState::Scanning));
            self.enable(false);
            self.note.set_text(t("Searching…", "Suche läuft…"));
        } else {
            self.note.set_text(t("The search did not start. Try again.", "Die Suche ist nicht gestartet. Versuche es nochmal."));
        }
    }

    fn connect(&self) {
        let Some(network) = self.network() else { return };
        let mut secret = [0; 65];
        let n = (self.key.get_text(&mut secret) as usize).min(secret.len());
        let good = network.security.accepts(&secret[..n]);
        let begun = good && radio::wifi_join(&network, &secret[..n]);
        forget(&mut secret);
        if begun {
            self.key.set_text("");
            self.tried.set(true);
            self.last.set(Some(WifiState::Associating));
            self.enable(false);
            self.note.set_text(t("Connecting…", "Verbinden…"));
        } else if good {
            self.note.set_text(t("The connection did not start. Try again.", "Die Verbindung ist nicht gestartet. Versuche es nochmal."));
        } else {
            self.note.set_text(t("The password has at least 8 characters.", "Das Passwort hat mindestens 8 Zeichen."));
        }
    }

    /// Called several times a second.
    pub fn tick(&self) {
        if let Some(since) = self.since.get() {
            if sys::uptime_ms().wrapping_sub(since) > SHOWN_MS {
                close();
            }
            return;
        }
        let now = radio::wifi_status().state;
        let last = self.last.replace(Some(now));
        if last == Some(now) {
            return;
        }
        match now {
            WifiState::Scanning | WifiState::Associating | WifiState::Authenticating => self.enable(false),
            WifiState::Connected => {
                self.enable(false);
                self.note.set_text(t("Connected. It continues by itself.", "Verbunden. Es geht von allein weiter."));
                found(Wireless::Connected);
                self.since.set(Some(sys::uptime_ms()));
            }
            WifiState::Disconnected => {
                if self.tried.replace(false) {
                    found(Wireless::Failed);
                    self.enable(true);
                    self.note.set_text(match radio::wifi_refusal() {
                        Some(WifiRefusal::Password | WifiRefusal::Handshake) => t("That did not work. Check the password.", "Das hat nicht geklappt. Prüfe das Passwort."),
                        Some(WifiRefusal::Association) => t("No answer or refused. Move closer or check the router.", "Keine Antwort oder abgelehnt. Gehe näher oder prüfe den Router."),
                        Some(WifiRefusal::Unsupported) => t("Not supported yet. Set the router to WPA2 or WPA2/WPA3.", "Noch nicht unterstützt. Wähle im Router WPA2 oder WPA2/WPA3."),
                        _ => t("That did not work. Try again or choose another one.", "Das hat nicht geklappt. Versuche es nochmal oder nimm ein anderes."),
                    });
                    return;
                }
                let (all, missing) = networks();
                let mut items = String::from(t("Choose a network", "Netzwerk auswählen"));
                all.iter().for_each(|n| items.push_str(&format!("|{}", name(n))));
                self.note.set_text(if missing {
                    t("Some networks are hidden. Set the router to WPA2 or WPA2/WPA3.", "Nicht alle Netze gehen. Wähle im Router WPA2 oder WPA2/WPA3.")
                } else if all.is_empty() { t("No network was found.", "Es wurde kein Netzwerk gefunden.") } else { "" });
                *self.networks.borrow_mut() = all;
                self.list.set_items(&items);
                self.list.set_selected_index(0);
                self.enable(true);
            }
        }
    }
}
