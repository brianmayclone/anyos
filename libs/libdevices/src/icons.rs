//! Device icons shared by the tree, the detail header and Settings.
//! The drawings live in `assets/icons/devices`, see `docs/icons.md`.
use crate::model::{Binding, Class};
use alloc::{format, vec, vec::Vec};
use libanyui_client::Icon;

const DIR: &str = "/System/media/icons/devices";

fn name(class: Class) -> &'static str {
    use Class::*;
    match class {
        Graphics => "graphics",
        Monitor => "monitor",
        Audio => "audio",
        Camera => "camera",
        Network => "network",
        Bluetooth => "bluetooth",
        Drive => "drive",
        Storage => "storage",
        Usb => "usb",
        Keyboard => "keyboard",
        Mouse => "mouse",
        Input => "input",
        Printer => "printer",
        Ports => "ports",
        Processor => "processor",
        Memory => "memory",
        Security => "security",
        Sensors => "sensors",
        Fans => "fans",
        Power => "power",
        Smbus => "smbus",
        System => "system",
        Other => "other",
    }
}

fn load(name: &str, size: u32) -> Option<Icon> {
    Icon::load_scaled(&format!("{DIR}/{name}.ico"), size)
}

pub fn pixels(class: Class, state: Binding, size: u32) -> Vec<u32> {
    draw(name(class), state, size)
}
/// An adapter for radio networks instead of the socket for a cable
pub fn wireless(state: Binding, size: u32) -> Vec<u32> {
    draw("wireless", state, size)
}
fn draw(name: &str, state: Binding, size: u32) -> Vec<u32> {
    let Some(mut icon) = load(name, size).or_else(|| load("other", size)) else {
        return vec![0; (size * size) as usize];
    };
    let badge = match state {
        Binding::Missing => load("badge-missing", size),
        Binding::Failed => load("badge-failed", size),
        _ => None,
    };
    if let Some(badge) = badge {
        icon.overlay(&badge);
    }
    icon.pixels
}
