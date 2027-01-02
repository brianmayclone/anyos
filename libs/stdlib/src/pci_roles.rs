//! PCI roles shared by device inventory and Windows driver discovery.

/// Intel speech accelerators have no consumer in anyOS.
pub fn intel_gna(vendor: u16, product: u16, class: [u8; 3]) -> bool {
    vendor == 0x8086 && class[..2] == [8, 0x80]
        && matches!(product, 0x1911 | 0x3190 | 0x4511 | 0x4c11 | 0x4e11 | 0x464f | 0x5a11 | 0x8a11 | 0x9a11 | 0xa74f)
}

/// Keep controller discovery and authorization with the native bus manager.
/// Downstream devices are evaluated separately.
pub fn windows_update(vendor: u16, product: u16, class: [u8; 3]) -> bool {
    !intel_gna(vendor, product, class)
        && !(vendor == 0x8086 && product == 0x15bf && class[..2] == [8, 0x80])
}
