// SPDX-License-Identifier: MIT
use super::*;

pub(super) fn apply(pci: PciDevice, inserted: bool) -> bool {
    if !inserted {
        return remove(&pci);
    }
    if !current(&pci) {
        return true;
    }
    match init::probe(&pci) {
        Ok(()) => {
            register(pci);
            true
        }
        // Firmware may still be using the DMA engine. Do not cut it off
        // or offer a second driver access to the controller.
        Err(init::Failure::Firmware) => true,
        Err(init::Failure::Owned) => !stop_dma(&pci) || !current(&pci),
    }
}
