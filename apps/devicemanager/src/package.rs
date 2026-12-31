//! The one-time test of an installed graphics package for Windows.
use super::{display, stayed, t, Manager, Node};
use alloc::{format, rc::Rc, string::String};
use core::cell::RefCell;
use libanyui_client::{self as ui, Widget};

/// Place and kind of the selected device, if it has such a package
fn selected(m: &Manager) -> Option<([u8; 3], [u16; 2])> {
    let Some(Node::Item(i)) = m.nodes.get(m.tree.selected() as usize).filter(|_| !m.read_only) else {
        return None;
    };
    let (at, id, _) = m.devices[*i].hardware?.target()?;
    display::installed(id).then_some((at, id))
}

pub(super) fn describe(m: &Manager) -> Option<(&'static str, String)> {
    let (_, id) = selected(m)?;
    let field = t("Windows driver", "Windows-Treiber");
    if !display::testable(id) {
        m.graphics.set_visible(false);
        return Some((field, t("Stored, does not start by itself", "Abgelegt, startet nicht von selbst").into()));
    }
    let (icon, hint, value) = if display::requested(id) {
        (
            "arrow-back-up",
            t("Call off the test of the installed driver", "Test des installierten Treibers absagen"),
            t("Test at the next start", "Test beim nächsten Start"),
        )
    } else {
        (
            "device-desktop",
            t("Try the installed driver once", "Installierten Treiber einmal testen"),
            t("Installed, one-time test available", "Installiert, einmaliger Test möglich"),
        )
    };
    m.graphics.set_visible(true);
    m.graphics.set_system_icon(icon, ui::IconType::Outline, ui::theme::colors().text, 19);
    m.graphics.set_tooltip(hint);
    m.graphics.set_enabled(true);
    Some((field, value.into()))
}

/// Ask for the test, or call it off. False if the button is not for this.
pub(super) fn click(state: &Rc<RefCell<Manager>>) -> bool {
    let (owner, name, [bus, slot, function], id) = {
        let m = state.borrow();
        let Some((at, id)) = selected(&m).filter(|(_, id)| display::testable(*id)) else { return false };
        let Some(Node::Item(i)) = m.nodes.get(m.tree.selected() as usize) else { return false };
        (m.win, m.devices[*i].name.clone(), at, id)
    };
    let (verb, labels) = if display::requested(id) {
        (
            "package-cancel",
            [
                t("Call off the driver test", "Treibertest absagen"),
                t("Keep the usual picture at the next start?", "Beim nächsten Start das bisherige Bild behalten?"),
                t("Call off", "Absagen"),
            ],
        )
    } else {
        (
            "package-try",
            [
                t("Try the driver at the next start", "Treiber beim nächsten Start testen"),
                t(
                    "If the screen stays dark, turn the computer off and on again.\nThe test is not repeated.",
                    "Bleibt der Bildschirm dunkel, schalten Sie das Gerät aus und wieder ein.\nDer Test wird nicht wiederholt.",
                ),
                t("Try once", "Einmal testen"),
            ],
        )
    };
    stayed::confirm(state, owner, &name, labels, format!("driverctl {verb} {bus:02x}:{slot:02x}.{function}"));
    true
}
