//! Classification is independent of whether the kernel bound a driver.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Binding {
    Detected,
    Bound,
    Missing,
    Failed,
}

impl From<u8> for Binding {
    fn from(code: u8) -> Self {
        match code {
            1 => Self::Bound,
            2 => Self::Missing,
            3 => Self::Failed,
            _ => Self::Detected,
        }
    }
}

impl Binding {
    pub fn problem(self) -> bool {
        matches!(self, Self::Missing | Self::Failed)
    }
}

extern crate alloc;
use self::alloc::string::String;

impl Hardware {
    /// Place, identifiers and class of a device that a driver package can
    /// serve: PCI without bridges, and Bluetooth adapters on USB
    pub fn target(self) -> Option<([u8; 3], [u16; 2], [u8; 3])> {
        match self {
            Self::Pci { location, id, class } if class[0] != 6 => Some((location, id, class)),
            Self::Usb { controller: 3, address, interface: 0, id, class: class @ [0xe0, 1, 1], .. } => {
                Some(([0xff, address, 0], id, class))
            }
            _ => None,
        }
    }
}

/// Only numeric hardware descriptors may enter the public report. Never
/// serialize display names, device paths, serial numbers or driver logs.
#[derive(Clone, Copy, PartialEq)]
pub enum Hardware {
    Pci {
        location: [u8; 3],
        id: [u16; 2],
        class: [u8; 3],
    },
    Usb {
        controller: u8,
        port: u8,
        address: u8,
        interface: u8,
        id: [u16; 2],
        class: [u8; 3],
    },
    Tpm2 {
        method: u32,
    },
}

pub fn driver_report(devices: impl IntoIterator<Item = (Binding, Hardware)>) -> String {
    use core::fmt::Write;
    let mut report = String::new();
    for (binding, hardware) in devices {
        let status = match binding {
            Binding::Missing => "unbound",
            Binding::Failed => "failed",
            _ => continue,
        };
        let (id, class) = match hardware {
            Hardware::Pci {
                location: [bus, slot, function],
                id,
                class,
            } => {
                write!(report, "{status} PCI {bus:02X}:{slot:02X}.{function}").unwrap();
                (id, class)
            }
            Hardware::Usb {
                controller,
                port,
                address,
                interface,
                id,
                class,
            } => {
                let kind = match controller {
                    1 => "UHCI",
                    2 => "EHCI",
                    3 => "xHCI",
                    4 => "OHCI",
                    _ => "unknown",
                };
                write!(
                    report,
                    "{status} USB {kind} port={port} address={address} interface={interface}"
                )
                .unwrap();
                (id, class)
            }
            Hardware::Tpm2 { method } => {
                writeln!(report, "{status} ACPI TPM2 start_method={method}").unwrap();
                continue;
            }
        };
        let [vendor, product] = id;
        let [a, b, c] = class;
        writeln!(
            report,
            " id={vendor:04X}:{product:04X} class={a:02X}:{b:02X}:{c:02X}"
        )
        .unwrap();
    }
    report
}

#[cfg(test)]
mod report_tests {
    use super::*;

    fn pci(slot: u8) -> Hardware {
        Hardware::Pci {
            location: [0, slot, 0],
            id: [0x1b36, 5],
            class: [0, 0xff, 0],
        }
    }

    #[test]
    fn empty_or_healthy_inventory_has_nothing_to_copy() {
        assert!(driver_report([]).is_empty());
        assert!(driver_report([(Binding::Bound, pci(1)), (Binding::Detected, pci(2))]).is_empty());
    }

    #[test]
    fn identical_ids_keep_their_distinct_locations() {
        assert_eq!(driver_report([(Binding::Missing, pci(16)), (Binding::Failed, pci(17))]),
            "unbound PCI 00:10.0 id=1B36:0005 class=00:FF:00\nfailed PCI 00:11.0 id=1B36:0005 class=00:FF:00\n");
    }

    #[test]
    fn mixed_inventory_reports_only_problem_devices() {
        let usb = Hardware::Usb {
            controller: 3,
            port: 4,
            address: 7,
            interface: 1,
            id: [0x12, 0x34],
            class: [3, 1, 2],
        };
        assert_eq!(driver_report([(Binding::Bound, pci(1)), (Binding::Failed, usb),
            (Binding::Missing, Hardware::Tpm2 { method: 7 })]),
            "failed USB xHCI port=4 address=7 interface=1 id=0012:0034 class=03:01:02\nunbound ACPI TPM2 start_method=7\n");
    }
}

macro_rules! classes {
    ($($kind:ident => ($en:literal, $de:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
        pub enum Class { $($kind),+ }
        impl Class {
            pub fn label(self, german: bool) -> &'static str {
                match self { $(Self::$kind => if german { $de } else { $en }),+ }
            }
        }
    }
}

classes! {
    Graphics => ("Display adapters", "Grafikkarten"),
    Monitor => ("Monitors", "Monitore"),
    Audio => ("Sound and multimedia", "Audio und Multimedia"),
    Camera => ("Cameras", "Kameras"),
    Network => ("Network adapters", "Netzwerkadapter"),
    Bluetooth => ("Bluetooth adapters", "Bluetooth-Adapter"),
    Drive => ("Disk drives", "Laufwerke"),
    Storage => ("Storage controllers", "Speichercontroller"),
    Usb => ("USB controllers and devices", "USB-Controller und Geräte"),
    Keyboard => ("Keyboards", "Tastaturen"),
    Mouse => ("Pointing devices", "Zeigegeräte"),
    Input => ("Input devices", "Eingabegeräte"),
    Printer => ("Printers", "Drucker"),
    Ports => ("Ports", "Anschlüsse"),
    Processor => ("Processors", "Prozessoren"),
    Memory => ("Memory", "Arbeitsspeicher"),
    Security => ("Security devices", "Sicherheitsgeräte"),
    Sensors => ("Sensors", "Sensoren"),
    Fans => ("Fans", "Lüfter"),
    Power => ("Power supplies", "Stromversorgung"),
    Smbus => ("SMBus controllers", "SMBus-Controller"),
    System => ("System devices", "Systemgeräte"),
    Other => ("Other devices", "Weitere Geräte"),
}

pub fn pci([major, sub, _]: [u8; 3]) -> Class {
    use Class::*;
    match (major, sub) {
        (0, 1) | (3, _) => Graphics,
        (1, _) | (8, 5) => Storage,
        (13, 0x11) => Bluetooth,
        (2, _) | (13, _) => Network,
        (4, _) => Audio,
        (5, _) => Memory,
        (7, _) => Ports,
        (9, 0) => Keyboard,
        (9, 2) => Mouse,
        (9, _) => Input,
        (11, _) => Processor,
        (12, 3) => Usb,
        (12, 5) => Smbus,
        (16, _) => Security,
        (17, 0x10) => Sensors,
        (6 | 8 | 12 | 17 | 18, _) => System,
        _ => Other,
    }
}

pub fn usb([major, sub, protocol]: [u8; 3]) -> Class {
    use Class::*;
    match (major, sub, protocol) {
        (1, _, _) => Audio,
        (2, 2, 0..=6) => Ports, // CDC abstract control model
        (2 | 10, _, _) => Network,
        (3, 1, 1) => Keyboard,
        (3, 1, 2) => Mouse,
        (3, _, _) => Input,
        (7, _, _) => Printer,
        (8, _, _) => Drive,
        (11, _, _) => Security,
        (14, _, _) => Camera,
        (0xe0, 1, 1) => Bluetooth,
        _ => Usb,
    }
}

/// A Bluetooth adapter has one interface for data and more for voice. All carry
/// the name of the device, which often is only "Bluetooth". `texts` are the
/// words for an adapter and for voice in the language of the user.
pub fn usb_name(name: String, class: [u8; 3], interface: u8, texts: [&str; 2]) -> String {
    if usb(class) != Class::Bluetooth {
        return name;
    }
    let mut name = match name.trim() {
        "" | "Bluetooth" => String::from(texts[0]),
        _ => name,
    };
    if interface > 0 {
        name.push_str(" · ");
        name.push_str(texts[1]);
    }
    name
}

pub fn hal(path: &str, driver: &str, kind: u8) -> Class {
    use Class::*;
    if path == "/dev/kbd" {
        return Keyboard;
    }
    if path == "/dev/mouse" {
        return Mouse;
    }
    if path.starts_with("/dev/tty") {
        return Ports;
    }
    if path.starts_with("/dev/fan") {
        return Fans;
    }
    if path.starts_with("/dev/tpm") {
        return Security;
    }
    if driver.eq_ignore_ascii_case("SMBus") {
        return Smbus;
    }
    match kind {
        0 => Drive,
        1 => Ports,
        2 => Network,
        3 => Graphics,
        4 => Input,
        5 => Audio,
        7 => Sensors,
        8 => Monitor,
        9 => System,
        _ => Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_faults_receive_a_badge() {
        for code in 0..=255 {
            assert_eq!(Binding::from(code).problem(), code == 2 || code == 3);
            assert_eq!(Binding::from(code) == Binding::Missing, code == 2);
        }
    }
    #[test]
    fn controllers_are_distinct_from_disks_and_interfaces() {
        assert_eq!(pci([0x0c, 5, 0]), Class::Smbus);
        assert_eq!(pci([0x0c, 3, 0x30]), Class::Usb);
        assert_eq!(pci([1, 6, 1]), Class::Storage);
        assert_eq!(pci([3, 0, 0]), Class::Graphics);
        assert_eq!(pci([4, 3, 0]), Class::Audio);
        assert_eq!(usb([2, 2, 0]), Class::Ports);
        assert_eq!(usb([2, 2, 6]), Class::Ports);
        assert_eq!(usb([2, 6, 0]), Class::Network);
        assert_eq!(usb([8, 6, 0x50]), Class::Drive);
        assert_eq!(usb([1, 3, 0]), Class::Audio);
        assert_eq!(usb([3, 1, 2]), Class::Mouse);
        assert_eq!(usb([3, 0, 2]), Class::Input);
        assert_eq!(usb([0xe0, 1, 1]), Class::Bluetooth);
        let named = |name: &str, class, interface| {
            usb_name(name.into(), class, interface, ["Bluetooth-Adapter", "Sprache"])
        };
        assert_eq!(named("Bluetooth", [0xe0, 1, 1], 0), "Bluetooth-Adapter");
        assert_eq!(named("Bluetooth", [0xe0, 1, 1], 1), "Bluetooth-Adapter · Sprache");
        assert_eq!(named("BT 5.3 Dongle", [0xe0, 1, 1], 0), "BT 5.3 Dongle");
        assert_eq!(named("Bluetooth", [3, 1, 1], 1), "Bluetooth");
        assert_eq!(hal("/dev/kbd", "", 4), Class::Keyboard);
        assert_eq!(hal("/dev/blk0", "", 0), Class::Drive);
        assert_eq!(hal("/dev/tpm0", "", 1), Class::Security);
        assert_eq!(hal("/dev/fan0", "", 7), Class::Fans);
        assert_eq!(Class::Fans.label(true), "Lüfter");
    }
}
