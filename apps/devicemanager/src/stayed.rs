//! Drivers that stayed on this computer after a visit of Remote Driver
//! Assistance. driverctl removes them or tries a blocked one again, after an
//! administrator has allowed it.
use super::{model::Hardware, question, t, Manager, Node};
use alloc::{format, rc::Rc, string::String};
use anyos_std::{driver_visit, process};
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use ui::Widget;

const TOOL: &str = "/System/bin/driverctl";

#[derive(Clone, PartialEq)]
pub struct Stayed {
    pub name: String,
    state: String,
    why: String,
}
impl Stayed {
    pub fn of(hw: Hardware) -> Option<Self> {
        let Hardware::Pci { location: [bus, slot, function], id: [vendor, device], .. } = hw else { return None };
        let place = format!("{bus:02x}:{slot:02x}.{function:x} {vendor:04x}:{device:04x}");
        driver_visit::stayed().lines().find_map(|line| {
            let mut parts = line.split('\t');
            let (name, at, state, why) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            (at == place && state != "offered").then(|| Self { name: name.into(), state: state.into(), why: why.into() })
        })
    }
    pub fn blocked(&self) -> bool {
        self.state == "blocked"
    }
    pub fn about(&self) -> String {
        let state = match self.state.as_str() {
            "running" => t("from a visit", "aus einem Besuch"),
            "blocked" => t("from a visit, switched off", "aus einem Besuch, abgeschaltet"),
            "waiting" | "starting" => t("from a visit, after a restart", "aus einem Besuch, nach einem Neustart"),
            "skipped" if self.why == "anyOS uses the device itself" => {
                t("from a visit, unused: anyOS now has its own", "aus einem Besuch, unbenutzt: anyOS hat jetzt einen eigenen")
            }
            _ => t("from a visit, not in use", "aus einem Besuch, nicht in Benutzung"),
        };
        format!("{}, {state}", self.name)
    }
}

/// Removes the driver of the selected device. False if it has none.
pub fn remove(state: &Rc<RefCell<Manager>>) -> bool {
    let about = t("It no longer loads after the next restart.", "Er lädt nach dem nächsten Neustart nicht mehr.");
    ask(state, "remove", [t("Remove driver from a visit", "Treiber aus einem Besuch entfernen"), about, t("Remove", "Entfernen")])
}
/// Loads a blocked one with the next start again.
pub fn retry(state: &Rc<RefCell<Manager>>) {
    let about = t(
        "The computer stopped with it before. It loads with the next restart.",
        "Damit blieb der Rechner zuvor stehen. Er lädt beim nächsten Neustart.",
    );
    ask(state, "retry", [t("Try the driver again", "Treiber erneut versuchen"), about, t("Try again", "Versuchen")]);
}

fn ask(state: &Rc<RefCell<Manager>>, verb: &'static str, [title, about, action]: [&str; 3]) -> bool {
    let (owner, device, driver) = {
        let m = state.borrow();
        let Some(Node::Item(at)) = m.nodes.get(m.tree.selected() as usize) else { return false };
        let d = &m.devices[*at];
        let Some(driver) = d.hardware.and_then(Stayed::of) else { return false };
        (m.win, d.name.clone(), driver)
    };
    confirm(state, owner, &device, [title, about, action], format!("driverctl {verb} {}", driver.name));
    true
}

/// Run driverctl once, keeping the dialog open until authorization finishes.
pub(super) fn confirm(state: &Rc<RefCell<Manager>>, owner: ui::Window, device: &str,
                      [title, about, action]: [&str; 3], command: String) {
    let (win, info, ok) = question(&owner, title, device, about, action, 158);
    let state = state.clone();
    ok.on_click(move |_| {
        let waiting = t("Waiting for permission…", "Warten auf die Erlaubnis…");
        run(&state, (win, info, ok), &command, [waiting, ""]);
    });
}
/// Run driverctl for an open question, which closes when that worked. The
/// texts are shown meanwhile and at the end.
pub(super) fn run(state: &Rc<RefCell<Manager>>, (win, info, ok): (ui::Window, ui::Label, ui::Button),
                  command: &str, [waiting, end]: [&'static str; 2]) {
    ok.set_enabled(false);
    let tool = process::spawn(TOOL, command);
    if tool == u32::MAX {
        info.set_text(t("Nothing was changed.", "Es wurde nichts geändert."));
        return;
    }
    info.set_text(waiting);
    let (state, timer) = (state.clone(), Rc::new(Cell::new(0)));
    let own = timer.clone();
    timer.set(ui::set_timer(200, move || {
        let code = process::try_waitpid(tool);
        if code == process::STILL_RUNNING {
            return;
        }
        ui::kill_timer(own.get());
        if code == 0 {
            win.destroy();
            state.borrow_mut().populate(true);
            if !end.is_empty() {
                ui::MessageBox::show(ui::MessageBoxType::Info, end, None);
            }
        } else {
            info.set_text(t("Could not confirm the change. Refresh and check.", "Änderung nicht bestätigt. Bitte aktualisieren und prüfen."));
            ok.set_enabled(true);
        }
    }));
}
