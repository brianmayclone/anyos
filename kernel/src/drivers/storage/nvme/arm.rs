//! Native ARM64 NVMe uses PCI DMA addresses equal to physical RAM addresses.
//! Barriers order coherent DMA, they cannot clean or invalidate a cache.
use super::*;
use crate::drivers::pci::arm as pci_arm;

/// Publish writes and finish reading consumed completions before ringing a
/// doorbell. The controller is outside the CPUs' inner shareable domain.
#[inline]
pub(super) fn before_mmio() {
    unsafe { core::arch::asm!("dmb osh", options(nostack, preserves_flags)) }
}

/// The phase bit or controller status was observed. Subsequent loads must
/// see the DMA data preceding it, even when a different CPU finishes the I/O.
#[inline]
pub(super) fn after_read() {
    unsafe { core::arch::asm!("dmb oshld", options(nostack, preserves_flags)) }
}

impl Drive {
    // No queue remains to acknowledge a late, level-triggered completion
    // once close() has run. Drain the posted mask write before closing it.
    pub(super) fn mask_before_close(&self) {
        if matches!(*self.interrupts.lock(), Interrupts::Single) {
            self.write32(REG_INTMS, u32::MAX);
            self.read32(REG_CSTS);
            after_read();
        }
    }

    pub(super) fn enable_interrupts(&'static self, pci: &PciDevice) {
        let Some((vector, msix)) = pci_arm::enable_irq(pci, interrupt) else { return };
        // One MSI-X table entry (index 0) or one INTx line for every CQ.
        listen(vector, self, u32::MAX);
        let mode = if msix {
            Interrupts::Table
        } else {
            // Admin completions are polled. Do not let a level IRQ starve the poller.
            self.write32(REG_INTMS, u32::MAX);
            Interrupts::Single
        };
        *self.interrupts.lock() = mode;
    }
}

fn attach(pci: &PciDevice) -> Result<(), &'static str> {
    if !pci_arm::dma_coherent() {
        return Err("PCI DMA needs coherence and a direct address space");
    }
    if drives().next().is_some() {
        return Err("only one NVMe controller is supported on ARM64");
    }
    let phys = pci_arm::bar_address(pci, 0).ok_or("missing register BAR")?;
    if phys == 0 || phys & 4095 != 0 {
        return Err("invalid register BAR");
    }
    // Never echo write-one-to-clear PCI status bits.
    let command = pci_config_read32(pci.bus, pci.device, pci.function, 4) & 0xffff;
    pci_config_write32(pci.bus, pci.device, pci.function, 4, command | 0x406);
    let enabled = pci_config_read32(pci.bus, pci.device, pci.function, 4);
    if enabled == u32::MAX || enabled & 6 != 6 {
        return Err("cannot enable memory decoding and bus mastering");
    }
    after_read();
    let result = try_attach(phys, Some(pci));
    if result.is_err() {
        pci_config_write32(pci.bus, pci.device, pci.function, 4, command & !4);
    }
    result
}

pub fn init_and_register(pci: &PciDevice) {
    if let Err(why) = attach(pci) {
        crate::serial_println!("NVMe: {}", why);
    }
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if let Err(why) = attach(pci) {
        crate::serial_println!("NVMe: {}", why);
        return None;
    }
    super::super::create_hal_driver("NVMe Controller")
}

/// Exercise the registered disk's read override and the storage flush path.
/// No media writes, even when the namespace contains existing partitions.
pub fn check_secondary() -> Option<bool> {
    let disk = drives().find(|d| d.disk != 0)?.disk;
    let mut sector = [0u8; 512];
    Some(super::super::blockdev::find_device(disk, None)
        .is_some_and(|dev| dev.read_sectors(0, 1, &mut sector))
        && super::super::flush_disk_checked(disk))
}
