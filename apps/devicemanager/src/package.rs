//! The graphics driver of a manufacturer: what became of it, and one button to
//! use it or not.
use super::{display, stayed, t, Manager, Node};
use libdevices::{about::{self, Shown}, at_work};
use alloc::{format, rc::Rc, string::String};
use anyos_std::{process, sys};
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
    let (at, id) = selected(m)?;
    let shown = about::shown(at, id);
    let on = shown == Shown::On;
    let runs = sys::windows_driver_status(at).is_some_and(|[_, state]| state == "running");
    let work = at_work::at(at);
    let text;
    let value = match shown {
        // It runs, but only finished work shows that the card computes with it.
        _ if runs => match &work {
            Some(w) if w.done > 0 => {
                text = format!("{} · {}: {}", t("In use", "In Benutzung"), t("finished 3D jobs", "fertige 3D-Aufträge"), w.done);
                text.as_str()
            }
            Some(_) => t("Running, no 3D work yet", "Läuft, noch keine 3D-Arbeit"),
            None => t("In use", "In Benutzung"),
        },
        Shown::Stored => t("Stored, not in use", "Abgelegt, nicht in Benutzung"),
        Shown::On => t("On, not in use right now", "Eingeschaltet, gerade nicht in Benutzung"),
        Shown::Off => t("Switched off", "Ausgeschaltet"),
        Shown::Failed => t("Did not work", "Hat nicht funktioniert"),
    };
    let (icon, hint) = if on {
        ("arrow-back-up", t("Stop using the graphics driver", "Grafiktreiber nicht mehr benutzen"))
    } else {
        ("device-desktop", t("Use the graphics driver", "Grafiktreiber benutzen"))
    };
    m.graphics.set_visible(shown != Shown::Stored);
    m.graphics.set_system_icon(icon, ui::IconType::Outline, ui::theme::colors().text, 19);
    m.graphics.set_tooltip(hint);
    m.graphics.set_enabled(true);
    Some((t("Graphics driver", "Grafiktreiber"), value.into()))
}

/// The card as its maker calls it, and the version of the driver that runs it now
pub(super) fn maker(m: &Manager) -> Option<(&'static str, String)> {
    let work = at_work::at(selected(m)?.0)?;
    let mut text = work.name;
    if !work.version.is_empty() {
        text = format!("{} · {}", text, work.version);
    }
    Some((t("Manufacturer driver", "Herstellertreiber"), text))
}

/// Use it, or stop using it. False if the button is not for this.
pub(super) fn click(state: &Rc<RefCell<Manager>>) -> bool {
    let (owner, name, at, id) = {
        let m = state.borrow();
        let Some((at, id)) = selected(&m) else { return false };
        let Some(Node::Item(i)) = m.nodes.get(m.tree.selected() as usize) else { return false };
        (m.win, m.devices[*i].name.clone(), at, id)
    };
    let [bus, slot, function] = at;
    let place = format!("{bus:02x}:{slot:02x}.{function}");
    if about::shown(at, id) != Shown::On {
        // It starts the driver and shows how it went.
        let window = process::spawn("/Applications/Settings.app/Settings", &format!("Settings --graphics-driver {place}"));
        if window != 0 && window != u32::MAX {
            process::detach(window);
        }
        return true;
    }
    let labels = [
        t("Stop using the graphics driver", "Grafiktreiber nicht mehr benutzen"),
        t("anyOS uses its own display again. The driver stays stored.", "anyOS nutzt wieder seine eigene Anzeige. Der Treiber bleibt abgelegt."),
        t("Switch off", "Ausschalten"),
    ];
    stayed::confirm(state, owner, &name, labels, format!("driverctl graphics-use off {place}"));
    true
}
