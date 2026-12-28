//! PCI devices that work without a driver of their own.

/// Bridges are managed by PCI enumeration and skipped by the binder. Memory of
/// the chipset, interrupt controllers, timers and the IOMMU are found by the
/// kernel in another way. Intel's Management Engine belongs to the firmware: a
/// driver for it brings the user nothing and would open a way to the firmware,
/// so nobody should look for one.
pub fn without_driver(vendor: u16, class: [u8; 2], place: (u8, u8, u8)) -> bool {
    match class {
        [5 | 6, _] | [8, 0..=4 | 6] => true,
        [7, 0x80] => vendor == 0x8086 && (place.0, place.1) == (0, 0x16),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::without_driver;

    #[test]
    fn parts_of_the_chipset_need_no_driver() {
        assert!(without_driver(0x8086, [6, 0], (0, 0, 0)));
        // Management Engine and power management of a Skylake desktop
        assert!(without_driver(0x8086, [7, 0x80], (0, 0x16, 0)));
        assert!(without_driver(0x8086, [5, 0x80], (0, 0x1f, 2)));
        assert!(without_driver(0x1022, [8, 6], (0, 0, 2)));
    }

    #[test]
    fn other_devices_do() {
        // Card readers, network, sound, a card in a slot, the serial port of
        // the Management Engine
        assert!(!without_driver(0x8086, [8, 5], (0, 0x1a, 0)));
        assert!(!without_driver(0x8086, [2, 0], (0, 0x1f, 6)));
        assert!(!without_driver(0x8086, [4, 3], (0, 0x1f, 3)));
        assert!(!without_driver(0x8086, [7, 0x80], (1, 0, 0)));
        assert!(!without_driver(0x1022, [7, 0x80], (0, 0x16, 0)));
        assert!(!without_driver(0x8086, [7, 0], (0, 0x16, 3)));
    }
}
