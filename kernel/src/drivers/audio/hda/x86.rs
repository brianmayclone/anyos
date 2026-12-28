//! What HDA on x86-64 does in another way than on ARM64, see `arm.rs`.
use super::*;
use crate::arch::x86::{apic, ioapic, irq, pad_host::DeviceMapping, pic};
use crate::drivers::pci_msi;
use crate::memory::virtual_mem;

pub(super) type Mapping = DeviceMapping;

/// The firmware has set up the controller.
#[inline(always)]
pub(super) fn prepare(_pci: &PciDevice) -> bool {
    true
}

/// 16 KiB of registers
#[inline(always)]
pub(super) fn map_registers(_pci: &PciDevice, bar0: u64, cavs: bool) -> Option<(u64, Option<Mapping>)> {
    if cavs {
        let mapping = DeviceMapping::new(bar0, 16384)?;
        return Some((mapping.base(), Some(mapping)));
    }
    Some((virtual_mem::map_mmio(PhysAddr::new(bar0), 4)?.as_u64(), None))
}

/// A page of memory that the controller reads or writes on its own
#[inline(always)]
pub(super) fn map_ring(frame: PhysAddr) -> Option<u64> {
    Some(virtual_mem::map_mmio(frame, 1)?.as_u64())
}

pub(super) enum Interrupt {
    Message(u8),
    Line(u8),
}

// The legacy IRQ field names the line of the old interrupt controller, or
// nothing at all. Prefer MSI, except on the early NVIDIA and ATI chipsets
// which announce it without delivering it.
#[inline(always)]
pub(super) fn listen(pci: &PciDevice, handler: fn(u8)) -> Option<Interrupt> {
    let quirky = pci.vendor_id == 0x10de || pci.vendor_id == 0x1002;
    let msi = if !quirky && apic::is_initialized() { pci_msi::enable_msi(pci) } else { None };
    let line = pci.interrupt_line;
    if let Some(vector) = msi {
        pci_msi::register_msi_handler(vector, handler);
        return Some(Interrupt::Message(vector));
    }
    ((3..16).contains(&line) && irq::register_irq(line, handler)).then_some(Interrupt::Line(line))
}

impl Interrupt {
    #[inline(always)]
    pub(super) fn number(&self) -> u8 {
        match *self {
            Self::Message(number) | Self::Line(number) => number,
        }
    }

    /// The driver can answer from now on.
    #[inline(always)]
    pub(super) fn open(self) {
        if let Self::Line(line) = self {
            if apic::is_initialized() {
                ioapic::unmask_irq(line);
            } else {
                pic::unmask(line);
            }
        }
    }
}
