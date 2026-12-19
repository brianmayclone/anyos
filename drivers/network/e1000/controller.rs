// SPDX-License-Identifier: MIT
//! Controller differences when using queue zero with legacy descriptors.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Controller {
    Pci,
    Pcie82574,
}

impl Controller {
    pub(super) fn identify(device: u16) -> Option<Self> {
        match device {
            0x100e | 0x100f => Some(Self::Pci),
            0x10d3 => Some(Self::Pcie82574),
            _ => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Pci => "Intel E1000",
            Self::Pcie82574 => "Intel 82574L",
        }
    }

    pub(super) fn driver(self) -> &'static str {
        match self {
            Self::Pci => "e1000",
            Self::Pcie82574 => "e1000e",
        }
    }
}

// BAR0 is a non-prefetchable register aperture, never an I/O port.
pub(super) fn registers(lo: u32, hi: u32) -> Option<u64> {
    let base = match lo & 15 {
        0 => (lo & !15) as u64,
        4 => ((hi as u64) << 32) | (lo & !15) as u64,
        _ => return None,
    };
    (base != 0 && base & 0x1ffff == 0 && base < (1 << 52)).then_some(base)
}

// Write back each completed descriptor, keeping the controller's other thresholds.
pub(super) fn tx_writeback(previous: u32) -> u32 {
    (previous & !(0x3f << 16)) | (1 << 16) | (1 << 24) | (1 << 22)
}
