// SPDX-License-Identifier: MIT
//! A class match is a probe candidate, never proof that a device is usable.
//! Composite devices are classified per interface, not by device class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    Audio,
    Serial,
    Rndis,
    Ethernet,
    Ncm,
    Hid,
    Printer,
    Storage,
    Uas,
    Hub,
    Camera,
    Bluetooth,
    Vendor,
    Other,
}

impl Class {
    pub(super) fn identify(class: u8, subclass: u8, protocol: u8) -> Self {
        match (class, subclass, protocol) {
            (1, _, _) => Self::Audio,
            (2, 2, 0..=6) => Self::Serial,
            (2, 2, 0xff) | (0xe0, 1, 3) => Self::Rndis,
            (2, 6, _) => Self::Ethernet,
            (2, 13, 0) => Self::Ncm,
            (3, _, _) => Self::Hid,
            (7, 1, 1 | 2) => Self::Printer,
            (8, 2 | 6, 0x50) => Self::Storage,
            (8, 6, 0x62) => Self::Uas,
            (9, _, _) => Self::Hub,
            (14, _, _) => Self::Camera,
            (0xe0, 1, 1) => Self::Bluetooth,
            (0xff, _, _) => Self::Vendor,
            _ => Self::Other,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Audio => "USB Audio",
            Self::Serial => "CDC ACM",
            Self::Rndis => "RNDIS",
            Self::Ethernet => "CDC ECM",
            Self::Ncm => "CDC NCM",
            Self::Hid => "HID",
            Self::Printer => "Printer",
            Self::Storage => "Mass Storage",
            Self::Uas => "UAS",
            Self::Hub => "USB Hub",
            Self::Camera => "USB Video",
            Self::Bluetooth => "Bluetooth",
            Self::Vendor => "Vendor specific",
            Self::Other => "USB",
        }
    }
}
