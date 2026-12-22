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

fn load(name: &str, size: u32) -> Option<Vec<u32>> {
    Icon::load_scaled(&format!("{DIR}/{name}.ico"), size).map(|icon| icon.pixels)
}

pub fn pixels(class: Class, state: Binding, size: u32) -> Vec<u32> {
    let mut pixels = load(name(class), size)
        .or_else(|| load("other", size))
        .unwrap_or_else(|| vec![0; (size * size) as usize]);
    let badge = match state {
        Binding::Missing => load("badge-missing", size),
        Binding::Failed => load("badge-failed", size),
        _ => None,
    };
    for (below, above) in pixels.iter_mut().zip(badge.unwrap_or_default()) {
        *below = over(above, *below);
    }
    pixels
}

/// Straight-alpha source-over.
fn over(src: u32, dst: u32) -> u32 {
    let (sa, da) = (src >> 24, dst >> 24);
    let keep = da * (255 - sa) / 255;
    let alpha = sa + keep;
    if alpha == 0 {
        return 0;
    }
    let mix = |shift: u32| {
        let (s, d) = (src >> shift & 255, dst >> shift & 255);
        (s * sa + d * keep) / alpha << shift
    };
    alpha << 24 | mix(16) | mix(8) | mix(0)
}
