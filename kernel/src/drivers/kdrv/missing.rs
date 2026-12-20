//! Sanitized PCI advisory records, deduplicated by hardware ID and class.

use crate::drivers::pci::PciDevice;
use alloc::vec::Vec;

pub(super) fn records(
    devices: &[PciDevice],
    bound: &[PciDevice],
    has_native_match: impl Fn(&PciDevice) -> bool,
) -> Vec<[u8; 8]> {
    let mut records = Vec::new();
    for dev in devices {
        // PCI bridges are managed by enumeration. Devices with a built-in
        // driver match may have failed initialization instead of missing a
        // driver. Preserve the advisory report's distinction.
        if dev.class_code == 0x06 || has_native_match(dev) {
            continue;
        }
        if bound.iter().any(|claimed| {
            (claimed.bus, claimed.device, claimed.function, claimed.vendor_id, claimed.device_id)
                == (dev.bus, dev.device, dev.function, dev.vendor_id, dev.device_id)
        }) {
            continue;
        }
        let [v0, v1] = dev.vendor_id.to_le_bytes();
        let [d0, d1] = dev.device_id.to_le_bytes();
        let key = [
            v0, v1, d0, d1, dev.class_code, dev.subclass, dev.prog_if, dev.revision_id,
        ];
        if !records.contains(&key) {
            records.push(key);
        }
    }
    records
}
