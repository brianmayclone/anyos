//! What HDA on ARM64 does in another way than on x86-64, see `x86.rs`.
use super::*;
use crate::drivers::pci::{arm as pci_arm, pci_config_read32, pci_config_write32};

/// Registers stay mapped for good.
pub(super) enum Mapping {}

/// The start of the kernel gave the controller its addresses. It may use them
/// and memory from here on.
pub(super) fn prepare(pci: &PciDevice) -> bool {
    if !pci_arm::dma_coherent() || pci_arm::bar_address(pci, 0).is_none() {
        crate::serial_println!("HDA: needs registers and coherent memory");
        return false;
    }
    // Never echo write-one-to-clear PCI status bits.
    let command = pci_config_read32(pci.bus, pci.device, pci.function, 4) & 0xffff;
    pci_config_write32(pci.bus, pci.device, pci.function, 4, command | 0x406);
    let enabled = pci_config_read32(pci.bus, pci.device, pci.function, 4);
    hal::device::after_read();
    enabled != u32::MAX && enabled & 6 == 6
}

pub(super) fn map_registers(pci: &PciDevice, _bar0: u64, _cavs: bool) -> Option<(u64, Option<Mapping>)> {
    let place = pci_arm::bar_address(pci, 0)?;
    Some((pci_arm::map_registers(pci, place, 4)?, None))
}

/// A page of memory that the controller reads or writes on its own. That
/// goes through the caches, see `prepare`.
pub(super) fn map_ring(frame: PhysAddr) -> Option<u64> {
    Some(phys_to_virt_or_identity(frame) as u64)
}

pub(super) struct Interrupt(u8);

pub(super) fn listen(pci: &PciDevice, handler: fn(u8)) -> Option<Interrupt> {
    Some(Interrupt(pci_arm::enable_irq(pci, handler)?.0))
}

impl Interrupt {
    pub(super) fn number(&self) -> u8 {
        self.0
    }

    /// The controller itself stays silent until its interrupts are allowed.
    pub(super) fn open(self) {}
}
