//! The menu for USB devices of a running machine.
use anyos_std::{format, i18n::{t, tf}, String, Vec};
use libavm::{gamepad, usb::{self, Use}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Game controller that both sides could use, 0 for none
    Pad(u32),
    /// Hand a device over, or take it back
    Lend(u32),
    Back(u32),
}

impl Choice {
    /// For the input of `avm boot`
    pub fn packet(self) -> [u8; 5] {
        let (kind, number) = match self {
            Self::Pad(token) => (0xfc, token),
            Self::Lend(number) => (libavm::USB_LEND, number),
            Self::Back(number) => (libavm::USB_BACK, number),
        };
        let mut packet = [kind; 5];
        packet[1..].copy_from_slice(&number.to_le_bytes());
        packet
    }
}

/// The devices with their names. One that does not tell its name in time shows
/// what kind of device it is.
pub fn list() -> Vec<usb::Candidate> {
    for _ in 0..15 {
        let found = usb::list();
        if found.iter().all(|c| c.named) {
            return found;
        }
        anyos_std::process::sleep(20);
    }
    usb::list()
}

/// Choices and their labels, None for those that only inform. `pad` is the
/// controller in use, and `mine` are the devices this machine was to get.
pub fn menu(
    pad: u32,
    pads: &[gamepad::Candidate],
    devices: &[usb::Candidate],
    mine: &[u32],
) -> (Vec<Option<Choice>>, String) {
    let mut lines: Vec<(Option<Choice>, String)> = Vec::new();
    if pad != 0 && pad != u32::MAX {
        lines.push((Some(Choice::Pad(0)), t("Disconnect USB gamepad").into()));
    } else {
        if pad == u32::MAX {
            lines.push((None, t("Gamepad unavailable").into()));
        }
        for (i, pad) in pads.iter().enumerate() {
            let label = format!("{} {}   ·   {:04X}:{:04X}", t("Connect gamepad"), i + 1, pad.vendor, pad.product);
            lines.push((Some(Choice::Pad(pad.token)), label));
        }
    }
    for device in devices {
        // The way for controllers leaves them to anyOS as well.
        let known = pads.iter().any(|p| (p.vendor, p.product) == (device.vendor, device.product));
        let own = mine.contains(&device.number);
        let name = &device.name;
        lines.push(match device.state {
            Use::Free | Use::Refused if known => continue,
            Use::Refused if own => (None, tf("\"{}\" was not allowed", &[name])),
            Use::Free | Use::Refused => (Some(Choice::Lend(device.number)), tf("Hand over \"{}\"", &[name])),
            Use::Volume => (None, tf("Eject \"{}\" first", &[name])),
            Use::Lent if own => (Some(Choice::Back(device.number)), tf("Take back \"{}\"", &[name])),
            Use::Asked if own => (None, tf("\"{}\" is on its way", &[name])),
            Use::Asked | Use::Lent => (None, tf("Another machine has \"{}\"", &[name])),
        });
    }
    if lines.is_empty() {
        lines.push((None, t("No suitable USB devices").into()));
    }
    let mut labels = String::new();
    for (i, (choice, label)) in lines.iter().enumerate() {
        if i > 0 {
            labels.push('|');
        }
        if choice.is_none() {
            labels.push('\u{1d}');
        }
        // A device names itself. The bar separates the lines of a menu.
        labels.extend(label.chars().filter(|c| *c != '|'));
    }
    (lines.into_iter().map(|l| l.0).collect(), labels)
}
