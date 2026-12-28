//! What this computer tells: its devices and the messages of its kernel.
//! Private things are removed here, before anything is sent.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{fs, net, sys};
use libassist::{
    clean,
    message::{Answer, Device, Thing},
    power::Power,
};

use crate::wifi;

/// The kernel keeps this much of its messages.
const LOG: usize = 32 << 10;
/// Enough of the last messages to find them again.
const TAIL: usize = 512;

/// Accounts, the name of the computer and the wireless networks around it.
fn names() -> Vec<String> {
    let mut buf = [0; 256];
    let n = sys::get_hostname(&mut buf) as usize;
    let mut names = vec![String::from_utf8_lossy(buf.get(..n).unwrap_or(&[])).trim_end_matches('\0').into()];
    names.extend(fs::read_dir("/Users").into_iter().flatten().map(|entry| entry.name));
    if net::wifi_available() {
        names.extend(net::wifi_scan_results(128).iter().map(|b| String::from_utf8_lossy(&b.ssid[..b.ssid_len]).into()));
        let now = net::wifi_status();
        names.push(String::from_utf8_lossy(&now.ssid[..now.ssid_len]).into());
    }
    names.extend(wifi::names());
    names.retain(|n: &String| n.len() > 2 && !matches!(n.as_str(), "anyos" | "anyOS" | "Shared" | "root"));
    names
}
pub fn cleaned(text: &str) -> String {
    let names = names();
    clean::text(text, &names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Also the charge in percent, if it is known.
pub fn power() -> (Power, Option<u32>) {
    match sys::power_sources() {
        Some(p) => (Power::new(p.slots, p.present, p.plugged_in, p.state), p.percent),
        None => (Power::Unknown, None),
    }
}

pub fn devices() -> Answer {
    let pci = sys::pci_devices().unwrap_or_default().into_iter().map(|d| Device {
        at: [d.bus, d.device, d.function],
        vendor: d.vendor,
        device: d.product,
        subsystem: d.subsystem.unwrap_or_default(),
        class: [d.class[0], d.class[1], d.class[2], d.revision],
        holder: if d.binding == 1 && d.driver.is_empty() { "yes".into() } else { d.driver },
    });
    let usb = sys::usb_interfaces().unwrap_or_default().into_iter().map(|d| {
        let state = ["on demand", "driver", "no driver", "driver failed"].get(d.binding as usize).unwrap_or(&"unknown");
        let [a, b, c] = d.class;
        cleaned(&format!("{:04x}:{:04x} interface {} {a:02x}:{b:02x}:{c:02x} {state} {}", d.vendor, d.product, d.interface, d.name))
    });
    Answer::Devices { pci: pci.collect(), usb: usb.collect() }
}

/// Messages of the kernel, each once.
#[derive(Default)]
pub struct Log {
    sent: u64,
    tail: Vec<u8>,
}
impl Log {
    /// From the start, or what came since the last time.
    pub fn read(&mut self, from: u64) -> Answer {
        let mut buf = vec![0; LOG];
        let n = sys::dmesg(&mut buf) as usize;
        buf.truncate(n);
        let known = (from != 0 && !self.tail.is_empty()).then(|| buf.windows(self.tail.len()).rposition(|w| w == self.tail)).flatten();
        let new = &buf[known.map_or(0, |at| at + self.tail.len())..];
        // The kernel may be in the middle of a line.
        let new = &new[..new.iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1)];
        if !new.is_empty() {
            self.tail = new[new.len().saturating_sub(TAIL)..].into();
        }
        self.sent = self.sent.max(from) + new.len() as u64;
        // One line for every file that is written says nothing about devices.
        let text = String::from_utf8_lossy(new);
        let text: String = text.split_inclusive('\n').filter(|l| !l.contains("[exfat-commit]")).collect();
        Answer::Log(self.sent.max(1), cleaned(&text))
    }
}

/// For the results: what a person calls it, and its numbers if there is no word.
pub fn name(thing: Thing, devices: &[Device]) -> String {
    use crate::t;
    let unknown = |vendor: u16, device: u16| format!("{} {vendor:04x}:{device:04x}", t("Device", "Gerät"));
    match thing {
        Thing::Pci(at) => match devices.iter().find(|d| d.at == at) {
            Some(d) if !kind(d).is_empty() => {
                let mut name = String::from(kind(d));
                name[..1].make_ascii_uppercase();
                name
            }
            Some(d) => unknown(d.vendor, d.device),
            None => t("A device", "Ein Gerät").into(),
        },
        Thing::Usb([vendor, product]) => format!("USB, {}", unknown(vendor, product)),
        Thing::Port(port) => format!("{} {port}", t("Device at USB port", "Gerät am USB-Anschluss")),
        Thing::Pointer => t("Trackpad and mouse", "Trackpad und Maus").into(),
    }
}

/// What a person calls this kind of device.
pub fn kind(device: &Device) -> &'static str {
    use crate::t;
    match (device.class[0], device.class[1]) {
        (2, 0x80) | (0x0d, _) => t("wireless network", "WLAN"),
        (2, _) => t("network", "Netzwerk"),
        (3, _) => t("graphics", "Grafik"),
        (4, _) => t("sound", "Ton"),
        (8, 5) => t("card reader", "Kartenleser"),
        (0x0c, 3) => "USB",
        (0x11, _) => t("sensors", "Sensoren"),
        _ if device.vendor == 0x10ec && device.device >> 8 == 0x52 => t("card reader", "Kartenleser"),
        _ => "",
    }
}
