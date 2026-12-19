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
    Bluetooth => ("Bluetooth", "Bluetooth"),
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
        assert_eq!(hal("/dev/kbd", "", 4), Class::Keyboard);
        assert_eq!(hal("/dev/blk0", "", 0), Class::Drive);
        assert_eq!(hal("/dev/tpm0", "", 1), Class::Security);
        assert_eq!(hal("/dev/fan0", "", 7), Class::Fans);
        assert_eq!(Class::Fans.label(true), "Lüfter");
    }
}
