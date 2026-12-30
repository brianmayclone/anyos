// SPDX-License-Identifier: MIT
//! PCI command sequencing shared by initial probe and recovery.
use super::{hotplug, pci_config_read32, pci_config_write32, PciDevice};

const MEMORY: u32 = 2;
const MASTER: u32 = 4;
const MASK: u32 = MEMORY | MASTER;

pub(super) enum Access {
    Firmware,
    Reset,
    Run,
}

impl Access {
    pub(super) fn set(self, pci: &PciDevice) -> bool {
        if !hotplug::current(pci) {
            return false;
        }
        let (bus, device, function) = (pci.bus, pci.device, pci.function);
        let command = || pci_config_read32(bus, device, function, 4) & 0xffff;
        let before = command();
        if before == 0xffff {
            return false;
        }
        let wanted = match self {
            // Access the handoff registers without changing firmware DMA ownership.
            Self::Firmware => MEMORY | (before & MASTER),
            Self::Reset => MEMORY,
            Self::Run => MASK,
        };
        if before & MASK == wanted {
            return true;
        }
        // Never echo write-one-to-clear PCI status bits.
        pci_config_write32(bus, device, function, 4, (before & !MASK) | wanted);
        let after = command();
        after != 0xffff && after & MASK == wanted && hotplug::current(pci)
    }
}
