//! Present the kernel's single graphics trial. Cancellation refers to the
//! displayed request, even if the device disappears before confirmation.
use super::{model::Hardware, stayed, t, Class, Manager, Node};
use alloc::{format, rc::Rc, string::String};
use anyos_std::graphics_trial::State;
use core::cell::RefCell;
use libanyui_client::{self as ui, Widget};

pub(super) type Status = Result<Option<([u8; 3], State)>, i32>;

// A pending request outlives removal. Another display may reuse the address.
fn trial_device(hardware: Option<Hardware>, at: [u8; 3]) -> bool {
    matches!(
        hardware,
        Some(Hardware::Pci {
            location,
            id: [0x8086, 0x9b41],
            class: [3, _, _],
        }) if location == at
    )
}

/// Whether the desktop is on the picture of the tested driver
fn runs(m: &Manager, at: [u8; 3]) -> bool {
    m.devices.iter().any(|d| {
        trial_device(d.hardware, at) && d.properties.iter().any(|(_, value)| value.ends_with("graphics driver (i915)"))
    })
}

fn choice(m: &Manager) -> Option<([u8; 3], State)> {
    if m.read_only {
        return None;
    }
    let (at, mode) = m.graphics_state.ok()??;
    match m.nodes.get(m.tree.selected() as usize)? {
        Node::Group(Class::Graphics) if matches!(mode, State::Pending(_)) => Some((at, mode)),
        Node::Item(i) if trial_device(m.devices[*i].hardware, at) => Some((at, mode)),
        _ => None,
    }
}

pub(super) fn describe(m: &Manager) -> Option<(&'static str, String)> {
    let choice = choice(m);
    m.graphics.set_visible(choice.is_some());
    let key = t("Intel driver", "Intel-Treiber");
    if m.graphics_state.is_err()
        && matches!(
            m.nodes.get(m.tree.selected() as usize),
            Some(Node::Group(Class::Graphics))
        )
    {
        return Some((key, t("Test status unknown", "Teststatus unklar").into()));
    }
    let ([bus, slot, function], mode) = choice?;
    let (icon, hint, value) = match mode {
        State::Available => (
            "device-desktop",
            t("Try the Intel driver once", "Intel-Treiber einmal testen"),
            t("One-time test available", "Einmaliger Test möglich").into(),
        ),
        State::Pending(_) => (
            "arrow-back-up",
            t("Cancel the Intel driver test", "Intel-Treibertest absagen"),
            format!(
                "{} · {bus:02x}:{slot:02x}.{function}",
                t("Scheduled", "Geplant")
            ),
        ),
        State::Selected => (
            "device-desktop",
            t("One boot only", "Nur für diesen Start"),
            if runs(m, [bus, slot, function]) {
                t("Running, for this boot only", "Läuft, nur für diesen Start")
            } else {
                t("Not active, see the system log", "Nicht aktiv, siehe Systemprotokoll")
            }
            .into(),
        ),
    };
    m.graphics
        .set_system_icon(icon, ui::IconType::Outline, ui::theme::colors().text, 19);
    m.graphics.set_tooltip(hint);
    m.graphics.set_enabled(mode != State::Selected);
    Some((key, value))
}

pub(super) fn connect(state: &Rc<RefCell<Manager>>) {
    let button = state.borrow().graphics;
    let state = state.clone();
    button.on_click(move |_| {
        let m = state.borrow();
        let Some(([bus, slot, function], mode)) = choice(&m) else {
            return;
        };
        let (command, labels) = match mode {
            State::Available => (
                format!("driverctl i915-test {bus} {slot} {function}"),
                [
                    t(
                        "Try the Intel driver at next boot",
                        "Intel-Treiber beim Neustart testen",
                    ),
                    t(
                        "If the screen stays dark, turn the computer off and on again.\nThe system will select a driver as usual.",
                        "Bleibt der Bildschirm dunkel, schalten Sie das Gerät aus und wieder ein.\nDanach gilt wieder die normale Treiberauswahl.",
                    ),
                    t("Try once", "Einmal testen"),
                ],
            ),
            State::Pending(number) => (
                format!("driverctl i915-cancel {bus} {slot} {function} {number}"),
                [
                    t("Cancel the Intel driver test", "Intel-Treibertest absagen"),
                    t(
                        "Keep the usual driver at next boot?",
                        "Beim Neustart den bisherigen Treiber behalten?",
                    ),
                    t("Keep driver", "Beibehalten"),
                ],
            ),
            State::Selected => return,
        };
        // A pending trial can also be cancelled from the group after removal.
        let name = m
            .devices
            .iter()
            .find(|device| trial_device(device.hardware, [bus, slot, function]))
            .map(|device| device.name.as_str())
            .filter(|name| !name.is_empty());
        let fallback = format!("Intel i915 · PCI {bus:02x}:{slot:02x}.{function}");
        stayed::confirm(&state, m.win, name.unwrap_or(&fallback), labels, command);
    });
}
