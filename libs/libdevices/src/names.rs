//! Names for PCI devices that no driver and no table of models names: what the
//! device is, and who made it.

/// The maker, as people know it
pub fn maker(vendor: u16) -> Option<&'static str> {
    Some(match vendor {
        0x1002 | 0x1022 => "AMD",
        0x1000 => "Broadcom LSI",
        0x100b => "National Semiconductor",
        0x102b => "Matrox",
        0x1033 | 0x1912 => "Renesas",
        0x1039 => "SiS",
        0x104c => "Texas Instruments",
        0x105a => "Promise",
        0x106b => "Apple",
        0x1077 => "QLogic",
        0x10b5 => "PLX",
        0x10b7 => "3Com",
        0x10de => "NVIDIA",
        0x10ec => "Realtek",
        0x1102 => "Creative",
        0x1106 => "VIA",
        0x111d => "IDT",
        0x1179 | 0x1e0f => "Kioxia",
        0x1180 => "Ricoh",
        0x1217 => "O2 Micro",
        0x1234 | 0x1b36 => "QEMU",
        0x1344 => "Micron",
        0x144d => "Samsung",
        0x14c3 => "MediaTek",
        0x14e4 => "Broadcom",
        0x15ad => "VMware",
        0x15b3 => "Mellanox",
        0x15b7 => "SanDisk",
        0x168c | 0x17cb => "Qualcomm Atheros",
        0x1969 => "Qualcomm Atheros",
        0x197b => "JMicron",
        0x1987 => "Phison",
        0x1af4 => "virtio",
        0x1b21 => "ASMedia",
        0x1b4b | 0x11ab => "Marvell",
        0x1b73 => "Fresco Logic",
        0x1c5c => "SK hynix",
        0x1cc1 => "ADATA",
        0x1d6a => "Aquantia",
        0x2646 => "Kingston",
        0x80ee => "VirtualBox",
        0x8086 | 0x8087 => "Intel",
        0xc0a9 => "Crucial",
        _ => return None,
    })
}

/// Cards that only exist in virtual machines. A real card that a machine was
/// given keeps the number of its maker.
pub fn virtual_card(vendor: u16) -> bool {
    matches!(vendor, 0x1234 | 0x1414 | 0x15ad | 0x1af4 | 0x1b36 | 0x80ee)
}

/// What a device is, from its class: English and German
pub fn role(class: [u8; 3]) -> (&'static str, &'static str) {
    match (class[0], class[1], class[2]) {
        (0, 1, _) | (3, 0, _) => ("graphics card", "Grafikkarte"),
        (3, ..) => ("graphics processor", "Grafikprozessor"),
        (1, 0, _) => ("SCSI controller", "SCSI-Controller"),
        (1, 1, _) => ("IDE controller", "IDE-Controller"),
        (1, 2, _) => ("floppy disk controller", "Diskettencontroller"),
        (1, 4, _) => ("RAID controller", "RAID-Controller"),
        (1, 6, _) => ("SATA controller", "SATA-Controller"),
        (1, 7, _) => ("SAS controller", "SAS-Controller"),
        (1, 8, _) => ("NVMe drive", "NVMe-Laufwerk"),
        (1, ..) => ("storage controller", "Speichercontroller"),
        (2, 0, _) => ("network adapter (cable)", "Netzwerkadapter (Kabel)"),
        (2, 0x80, _) | (0x0d, 0x20 | 0x21 | 0x80, _) => ("wireless network adapter", "WLAN-Adapter"),
        (2, ..) => ("network adapter", "Netzwerkadapter"),
        (4, 0, _) => ("video device", "Videogerät"),
        (4, 1 | 3, _) => ("sound device", "Audiogerät"),
        (4, ..) => ("multimedia device", "Multimediagerät"),
        (5, 0, _) => ("memory of the chipset", "Speicher des Chipsatzes"),
        (5, ..) => ("memory controller", "Speichercontroller des Prozessors"),
        (6, 0, _) => ("host bridge", "Hostbrücke"),
        (6, 1, _) => ("ISA bridge", "ISA-Brücke"),
        (6, 4 | 9, _) => ("PCI bridge", "PCI-Brücke"),
        (6, 7, _) => ("CardBus bridge", "CardBus-Brücke"),
        (6, ..) => ("bridge", "Brücke"),
        (7, 0, _) => ("serial port", "Serielle Schnittstelle"),
        (7, 1, _) => ("parallel port", "Parallele Schnittstelle"),
        (7, 3, _) => ("modem", "Modem"),
        (7, ..) => ("communication controller", "Kommunikationscontroller"),
        (8, 0, _) => ("interrupt controller", "Interrupt-Controller"),
        (8, 1, _) => ("DMA controller", "DMA-Controller"),
        (8, 2, _) => ("timer", "Zeitgeber"),
        (8, 3, _) => ("clock", "Uhr"),
        (8, 5, _) => ("SD card controller", "SD-Kartencontroller"),
        (8, 6, _) => ("memory protection for devices (IOMMU)", "Speicherschutz für Geräte (IOMMU)"),
        (9, 0, _) => ("keyboard", "Tastatur"),
        (9, 2, _) => ("mouse", "Maus"),
        (9, ..) => ("input device", "Eingabegerät"),
        (0x0b, ..) => ("processor", "Prozessor"),
        (0x0c, 0, _) => ("FireWire controller", "FireWire-Controller"),
        (0x0c, 3, 0) => ("USB 1.1 controller (UHCI)", "USB-1.1-Controller (UHCI)"),
        (0x0c, 3, 0x10) => ("USB 1.1 controller (OHCI)", "USB-1.1-Controller (OHCI)"),
        (0x0c, 3, 0x20) => ("USB 2.0 controller (EHCI)", "USB-2.0-Controller (EHCI)"),
        (0x0c, 3, 0x30) => ("USB 3 controller (xHCI)", "USB-3-Controller (xHCI)"),
        (0x0c, 3, 0x40) => ("USB4 host interface", "USB4-Hostschnittstelle"),
        (0x0c, 3, _) => ("USB controller", "USB-Controller"),
        (0x0c, 5, _) => ("SMBus controller", "SMBus-Controller"),
        (0x0c, ..) => ("bus controller", "Bus-Controller"),
        (0x0d, 0x11, _) => ("Bluetooth adapter", "Bluetooth-Adapter"),
        (0x0d, ..) => ("radio device", "Funkgerät"),
        (0x10, ..) => ("encryption controller", "Verschlüsselungscontroller"),
        (0x11, ..) => ("signal processor", "Signalprozessor"),
        (0x12, ..) => ("AI accelerator", "KI-Beschleuniger"),
        (8, ..) => ("system device", "Systemgerät"),
        _ => ("device", "Gerät"),
    }
}

/// The same for one interface of a USB device that tells no name
pub fn usb_role(class: [u8; 3]) -> (&'static str, &'static str) {
    match (class[0], class[1], class[2]) {
        (1, ..) => ("USB sound device", "USB-Audiogerät"),
        (2, 2, 0..=6) => ("USB serial port", "Serielle USB-Schnittstelle"),
        (2 | 10, ..) => ("USB network adapter", "USB-Netzwerkadapter"),
        (3, 1, 1) => ("USB keyboard", "USB-Tastatur"),
        (3, 1, 2) => ("USB mouse", "USB-Maus"),
        (3, ..) => ("USB input device", "USB-Eingabegerät"),
        (6, ..) => ("USB camera or phone", "USB-Kamera oder Telefon"),
        (7, ..) => ("USB printer", "USB-Drucker"),
        (8, ..) => ("USB drive", "USB-Laufwerk"),
        (9, ..) => ("USB hub", "USB-Hub"),
        (11, ..) => ("USB smart card reader", "USB-Chipkartenleser"),
        (14, ..) => ("USB camera", "USB-Kamera"),
        (0xe0, 1, 1) => ("Bluetooth adapter", "Bluetooth-Adapter"),
        (0xe0, ..) => ("USB radio device", "USB-Funkgerät"),
        _ => ("USB device", "USB-Gerät"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_cards_are_not_virtual() {
        assert!([0x1af4, 0x1b36, 0x1234, 0x15ad, 0x80ee].into_iter().all(virtual_card));
        assert!(![0x10de, 0x1002, 0x1022, 0x8086, 0x102b, 0xffff].into_iter().any(virtual_card));
    }

    #[test]
    fn every_class_has_a_name_in_both_languages() {
        for major in 0..=255 {
            for sub in 0..=255 {
                let (en, de) = role([major, sub, 0]);
                assert!(!en.is_empty() && de.starts_with(char::is_uppercase), "{major:x}:{sub:x}");
            }
        }
        assert_eq!(role([0x0c, 3, 0x30]).0, "USB 3 controller (xHCI)");
        assert_eq!(role([8, 6, 0]).1, "Speicherschutz für Geräte (IOMMU)");
        assert_eq!(role([2, 0, 0]).0, "network adapter (cable)");
        assert_eq!(usb_role([3, 1, 1]).1, "USB-Tastatur");
        assert_eq!(usb_role([0xff, 0, 0]).0, "USB device");
    }

    #[test]
    fn makers_are_found() {
        assert_eq!(maker(0x8086), Some("Intel"));
        assert_eq!(maker(0x10ec), Some("Realtek"));
        assert_eq!(maker(0xffff), None);
    }
}
