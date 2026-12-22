//! Optional AX201 installer test. A selection identifies an exact BSS
//! and authentication mode. No profile, automatic join or keyring writes.
extern crate alloc;
use alloc::{rc::Rc, string::String, vec::Vec};
use anyos_std::{format, net};
use core::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, Ordering},
};
use libanyui_client as ui;
use ui::Widget;

static OPEN: AtomicBool = AtomicBool::new(false);
pub(super) fn is_open() -> bool {
    OPEN.load(Ordering::Acquire)
}
fn tr(en: &'static str, de: &'static str) -> &'static str {
    if matches!(super::LANGUAGE.load(Ordering::Acquire), 1 | 4) {
        de
    } else {
        en
    }
}

fn candidates() -> Vec<net::BssInfo> {
    let mut list = net::wifi_scan_results(128);
    list.sort_by_key(|ap| core::cmp::Reverse(ap.rssi));
    let mut choices = Vec::<net::BssInfo>::new();
    for ap in list {
        // The driver decides which of the reported channels it may use.
        if ap.channel == 0
            || !matches!(
                ap.security,
                net::WifiSecurity::Wpa2Personal | net::WifiSecurity::Open
            )
            || !net::wifi_supports(ap.security)
        {
            continue;
        }
        let Some(name) = ap
            .ssid
            .get(..ap.ssid_len)
            .and_then(|b| core::str::from_utf8(b).ok())
        else {
            continue;
        };
        // A pipe would turn one SSID into multiple selectable controls.
        if name.trim().is_empty()
            || name.contains('|')
            || name.chars().any(char::is_control)
            || choices.iter().any(|b| {
                b.security == ap.security && b.ssid[..b.ssid_len] == ap.ssid[..ap.ssid_len]
            })
        {
            continue;
        }
        choices.push(ap);
    }
    choices
}

pub(super) fn open() {
    if !net::wifi_supports(net::WifiSecurity::Wpa2Personal) || OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let win = ui::Window::new_with_flags(
        "Intel Wi-Fi 6",
        -1,
        -1,
        460,
        272,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE | ui::WIN_FLAG_NO_MINIMIZE,
    );
    let colors = ui::theme::colors();
    win.add(&super::text(
        tr("Join Wi-Fi", "WLAN verbinden"),
        22,
        15,
        416,
        20,
        colors.text,
    ));
    win.add(&super::text(
        tr(
            "2.4 GHz · No passwords are saved.",
            "2,4 GHz · Passwörter werden nicht gespeichert.",
        ),
        22,
        49,
        416,
        13,
        colors.text_secondary,
    ));
    let prompt = tr("Select network…", "Netzwerk auswählen…");
    let list = ui::DropDown::new(prompt);
    list.set_position(22, 84);
    list.set_size(416, 32);
    win.add(&list);
    let key = ui::TextField::new();
    key.set_position(22, 126);
    key.set_size(416, 32);
    key.set_password_mode(true);
    key.set_max_length(64);
    key.set_placeholder(tr("Password", "Passwort"));
    key.set_enabled(false);
    win.add(&key);
    let label = super::text("", 22, 172, 416, 13, colors.text_secondary);
    win.add(&label);
    let refresh = super::button(tr("Scan", "Suchen"), 22, 214, 116);
    win.add(&refresh);
    let connect = tr("Join", "Verbinden");
    let action = super::button(connect, 300, 214, 138);
    action.set_enabled(false);
    win.add(&action);
    let choices = Rc::new(RefCell::new(Vec::<net::BssInfo>::new()));
    let selected = {
        let choices = choices.clone();
        move || {
            list.selected_index()
                .checked_sub(1)
                .and_then(|i| choices.borrow().get(i as usize).cloned())
        }
    };
    let get = selected.clone();
    list.on_selection_changed(move |_| {
        key.set_text("");
        let ap = get();
        let protected = ap
            .as_ref()
            .is_some_and(|ap| ap.security == net::WifiSecurity::Wpa2Personal);
        key.set_enabled(protected);
        action.set_enabled(ap.is_some());
        if protected {
            key.focus();
        }
        label.set_text(if ap.is_some() && !protected {
            tr(
                "Open network · unencrypted",
                "Offenes Netzwerk · unverschlüsselt",
            )
        } else {
            ""
        });
    });
    use net::WifiState::*;
    // Scanning or joining may complete between timer ticks. Invalidate the
    // rendered state on submission so an immediate result is still handled.
    let previous = Rc::new(Cell::new(None));
    let scan_state = previous.clone();
    let scan = move || {
        key.set_text("");
        key.set_enabled(false);
        action.set_enabled(false);
        list.set_enabled(false);
        if net::wifi_scan() {
            scan_state.set(Some(Scanning));
            refresh.set_enabled(false);
            label.set_text(tr("Scanning…", "Suche läuft…"));
        } else {
            label.set_text(tr("Scan unavailable", "Suche nicht verfügbar"));
        }
    };
    if net::wifi_status().state == Disconnected {
        scan();
    }
    refresh.on_click(move |_| scan());
    let join_state = previous.clone();
    action.on_click(move |_| {
        if net::wifi_status().connected {
            net::wifi_disconnect();
            return;
        }
        let Some(ap) = selected() else { return };
        let mut bytes = [0u8; 65];
        let n = key.get_text(&mut bytes) as usize;
        let accepted = bytes
            .get(..n)
            .is_some_and(|secret| ap.security.accepts(secret) && net::wifi_join(&ap, secret));
        for b in &mut bytes {
            unsafe { core::ptr::write_volatile(b, 0) }
        }
        key.set_text("");
        if accepted {
            join_state.set(Some(Associating));
            refresh.set_enabled(false);
            list.set_enabled(false);
            key.set_enabled(false);
            action.set_enabled(false);
            label.set_text(tr("Joining…", "Verbinden…"));
        } else {
            label.set_text(tr(
                "Check the network and password.",
                "Netzwerk und Passwort prüfen.",
            ));
        }
    });
    let timer = ui::set_timer(300, move || {
        let status = net::wifi_status();
        let last = previous.replace(Some(status.state));
        if last == Some(status.state) {
            return;
        }
        let idle = status.state == Disconnected;
        refresh.set_enabled(idle);
        list.set_enabled(idle);
        action.set_text(if status.connected {
            tr("Disconnect", "Trennen")
        } else {
            connect
        });
        action.set_enabled(status.connected);
        key.set_enabled(false);
        match status.state {
            Scanning => label.set_text(tr("Scanning…", "Suche läuft…")),
            Associating | Authenticating => label.set_text(tr("Joining…", "Verbinden…")),
            Connected => label.set_text(tr("Wi-Fi connected", "WLAN verbunden")),
            Disconnected => {
                key.set_text("");
                let aps = candidates();
                let mut items = String::from(prompt);
                for ap in &aps {
                    let name = core::str::from_utf8(&ap.ssid[..ap.ssid_len]).unwrap_or("");
                    items.push_str(&format!(
                        "|{} · {} · {} dBm",
                        ap.security.label(),
                        name,
                        ap.rssi
                    ));
                }
                let empty = aps.is_empty();
                *choices.borrow_mut() = aps;
                list.set_items(&items);
                list.set_selected_index(0);
                list.set_enabled(!empty);
                label.set_text(if matches!(last, Some(Associating | Authenticating)) {
                    tr(
                        "Could not join. Scan again.",
                        "Verbindung fehlgeschlagen. Erneut suchen.",
                    )
                } else if empty {
                    tr(
                        "No compatible networks found.",
                        "Keine passenden Netzwerke gefunden.",
                    )
                } else {
                    ""
                });
            }
        }
    });
    win.on_close(move |_| {
        ui::kill_timer(timer);
        OPEN.store(false, Ordering::Release);
    });
}
