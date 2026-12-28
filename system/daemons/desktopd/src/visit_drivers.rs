//! Says once that a driver from a visit of Remote Driver Assistance no longer
//! loads, and which device needs it.
use alloc::{format, string::String};
use anyos_std::{driver_visit, i18n::t, sys};
use libanyui_client as ui;

/// The drivers this user knows about.
const KNOWN: &str = "visit_drivers_off";

pub fn check() {
    let list = driver_visit::stayed();
    let devices = if list.is_empty() { Default::default() } else { sys::pci_devices().unwrap_or_default() };
    let mut off = String::new();
    let mut message = None;
    for line in list.lines() {
        let mut parts = line.split('\t');
        let (Some(name), Some(at), Some(state)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if !matches!(state, "blocked" | "skipped" | "failed") {
            continue;
        }
        // If anyOS has a driver of its own by now, nothing is missing.
        let place = |d: &sys::PciDeviceInfo| at.starts_with(&format!("{:02x}:{:02x}.{:x} ", d.bus, d.device, d.function));
        let Some(device) = devices.iter().find(|d| place(d) && matches!(d.binding, 2 | 3)) else { continue };
        off.push_str(name);
        off.push(' ');
        message.get_or_insert(match device.class {
            [2, ..] => "The network adapter does not work without it.",
            [4, ..] => "Sound does not work without it.",
            [8, 5, _] | [0xff, ..] if device.vendor == 0x10ec => "The card reader does not work without it.",
            [9, ..] => "The touchpad or mouse does not work without it.",
            _ => "One device does not work without it.",
        });
    }
    let profile = libconf_schema::profile("desktop");
    let known = profile.read_string(KNOWN).unwrap_or_default();
    if known == off {
        return;
    }
    // Without a note it would come again and again.
    if profile.write_string(KNOWN, &off).is_err() {
        return;
    }
    let new = off.split(' ').any(|name| !name.is_empty() && !known.split(' ').any(|k| k == name));
    if let Some(text) = message.filter(|_| new) {
        anyos_std::println!("desktopd: drivers of a visit are off: {}", off);
        let text = format!("{} {}", t(text), t("See Device Manager."));
        ui::show_notification(t("A driver was switched off"), &text, None, 10_000);
    }
}
