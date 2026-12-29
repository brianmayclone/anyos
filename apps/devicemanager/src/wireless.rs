//! Offer a single boot with the built-in wireless driver. The kernel checks
//! the adapter and records the choice only after administrator approval.
use super::{inventory::Device, model::Hardware, stayed, t, Manager, Node};
use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::wifi_trial::{self, State};
use core::cell::RefCell;
use libanyui_client::{self as ui, Widget};

pub(super) fn choice(m: &Manager) -> Option<([u8; 3], State)> {
    if m.read_only {
        return None;
    }
    let Node::Item(i) = m.nodes.get(m.tree.selected() as usize)? else {
        return None;
    };
    let Hardware::Pci {
        location,
        class: [2, 0x80, _],
        ..
    } = m.devices[*i].hardware?
    else {
        return None;
    };
    Some((location, wifi_trial::state(location)?))
}

pub(super) fn describe(button: ui::IconButton, mode: State) -> (&'static str, String) {
    let (icon, hint, value) = match mode {
        State::Available => (
            "wifi",
            t(
                "Try the built-in driver once",
                "Eigenen Treiber einmal testen",
            ),
            t("Built-in driver (test)", "Eigener Treiber (Test)"),
        ),
        State::Pending => (
            "arrow-back-up",
            t("Cancel the test", "Test absagen"),
            t("Test at next start", "Test beim Neustart"),
        ),
        State::Selected => (
            "wifi",
            t(
                "The previous driver returns at restart",
                "Beim Neustart gilt wieder der bisherige Treiber",
            ),
            t("Test for this boot", "Einmaliger Test"),
        ),
    };
    button.set_system_icon(icon, ui::IconType::Outline, ui::theme::colors().text, 19);
    button.set_tooltip(hint);
    button.set_enabled(mode != State::Selected);
    (t("Wi-Fi driver", "WLAN-Treiber"), value.into())
}

/// What a selected test came to, if the built-in driver does not run
pub(super) fn not_started(d: &Device, fields: &mut Vec<(&'static str, String)>) {
    let foreign = d.properties.iter().any(|(_, value)| value == t("Windows driver", "Windows-Treiber"));
    let Some(why) = &d.idle else { return };
    if let Some(last) = fields.last_mut() {
        last.1 = if foreign {
            t("Test not started, the Windows driver runs", "Test nicht gestartet, Windows-Treiber läuft")
        } else {
            t("Test not started", "Test nicht gestartet")
        }
        .into();
    }
    if foreign && !why.is_empty() {
        fields.push((t("Reason", "Grund"), why.clone()));
    }
}

/// The messages of the kernel in plain words. One without a translation stays.
pub(super) fn reason(message: &str) -> String {
    let is = |parts: &[&str]| parts.iter().any(|part| message.contains(part));
    let text = if is(&["switch blocked"]) {
        t("The radio is switched off", "Der Funk ist ausgeschaltet")
    } else if is(&["MSI", "DMA busy", "another driver"]) {
        t("The adapter was still in use at the start", "Der Adapter war beim Start noch in Betrieb")
    } else if is(&["does not answer", "not D0", "unstable device"]) {
        t("The adapter does not answer", "Der Adapter antwortet nicht")
    } else if is(&["board", "WRDS", "subsystem", "family mismatch"]) {
        t("This model is not supported yet", "Dieses Modell wird noch nicht unterstützt")
    } else if is(&["image", "firmware file", "Firmware file"]) {
        t("The firmware file is missing or damaged", "Die Firmwaredatei fehlt oder ist beschädigt")
    } else {
        message
    };
    text.into()
}

pub(super) fn connect(state: &Rc<RefCell<Manager>>) {
    let button = state.borrow().wireless;
    let state = state.clone();
    button.on_click(move |_| {
        let m = state.borrow();
        let Some(([bus, slot, function], mode)) = choice(&m) else {
            return;
        };
        let (verb, labels) = match mode {
            State::Available => (
                "wifi-test",
                [
                    t(
                        "Built-in Wi-Fi driver (test)",
                        "Eigener WLAN-Treiber (Test)",
                    ),
                    t(
                        "Only for the next start. Wi-Fi may not work.",
                        "Nur beim nächsten Start. Das WLAN kann dabei ausfallen.",
                    ),
                    t("Try once", "Einmal testen"),
                ],
            ),
            State::Pending => (
                "wifi-cancel",
                [
                    t("Wi-Fi at next start", "WLAN beim Neustart"),
                    t(
                        "Keeping the current driver cancels the scheduled test.",
                        "Mit „Beibehalten“ entfällt der geplante WLAN-Test.",
                    ),
                    t("Keep driver", "Beibehalten"),
                ],
            ),
            State::Selected => return,
        };
        let Some(Node::Item(i)) = m.nodes.get(m.tree.selected() as usize) else {
            return;
        };
        stayed::confirm(
            &state,
            m.win,
            &m.devices[*i].name,
            labels,
            format!("driverctl {verb} {bus} {slot} {function}"),
        );
    });
}
