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
    pci::pci_config_read32(pci.bus, pci.device, pci.function, 4) & 4 == 0
        && pci::revalidate(pci).is_some()
}
