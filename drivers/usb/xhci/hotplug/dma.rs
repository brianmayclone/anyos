// SPDX-License-Identifier: MIT
use crate::drivers::{
    pci::{self, PciDevice},
    usb,
};

// A failed identity check can also mean a transient configuration error.
// Only accept a clear Bus Master bit bracketed by matching identities.
pub(super) fn stop_dma(pci: &PciDevice) -> bool {
    if pci::revalidate(pci).is_none() {
        return false;
    }
    usb::cut_off([pci.bus, pci.device, pci.function]);
    // A non-posted PCIe request may outlive bus mastering. Sample Device
    // Status after cut_off's settling delay. Do not poll under XHCI_CTRL.
    let Some(status) = pci::capability(pci, 0x10).and_then(|at| at.checked_add(0x0a)) else {
        return false;
    };
    let pending = pci::pci_config_read16(pci.bus, pci.device, pci.function, status) & 0x20;
    pending == 0
        && pci::pci_config_read32(pci.bus, pci.device, pci.function, 4) & 4 == 0
        && pci::revalidate(pci).is_some()
}
