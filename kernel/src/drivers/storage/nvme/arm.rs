//! Native ARM64 NVMe uses PCI DMA addresses equal to physical RAM addresses.
//! Barriers order coherent DMA, they cannot clean or invalidate a cache.
use super::*;
use crate::drivers::pci::{pci_config_read32, pci_config_write32};
use crate::drivers::pci::arm as pci_arm;

/// One MSI-X table entry for all queues. `pci::arm` has set it up for good.
pub(super) struct Messages;

impl Messages {
    pub(super) fn vectors(&self) -> core::ops::Range<u8> {
        0..1
    }
    pub(super) fn program(&self) {}
}

/// The line stays closed until there are queues that can answer it.
pub(super) const SINGLE_AT_START: u64 = REG_INTMS;

/// For the log
pub(super) const EACH: &str = "one MSI-X interrupt";

pub(super) fn map_registers(pci: Option<&PciDevice>, phys: u64, pages: usize) -> Result<u64, &'static str> {
    pci_arm::map_registers(pci.ok_or("no PCI function")?, phys, pages).ok_or("registers outside BAR0")
}

pub(super) fn processors() -> usize {
    crate::arch::hal::cpu_count()
}

/// The controller answers, has room for the first queue and takes 4 KiB pages.
pub(super) fn usable(cap: u64, entries: u16) -> bool {
    cap != u64::MAX && entries >= ADMIN_QUEUE_SIZE && cap >> 48 & 0xf == 0
}

/// Every message goes to the first processor so far.
pub(super) fn spread(_messages: &mut Messages) {}

impl Drive {
    pub(super) fn queues_ready(&self) {
        if matches!(*self.interrupts.lock(), Interrupts::Single) {
            self.write32(REG_INTMC, 1);
        }
    }

    // No queue remains to acknowledge a late, level-triggered completion
    // once close() has run. Drain the posted mask write before closing it.
    pub(super) fn mask_before_close(&self) {
        if matches!(*self.interrupts.lock(), Interrupts::Single) {
            self.write32(REG_INTMS, u32::MAX);
            self.read32(REG_CSTS);
            hal::device::after_read();
        }
    }

    pub(super) fn enable_interrupts(&'static self, pci: &PciDevice) {
        let Some((vector, msix)) = pci_arm::enable_irq(pci, interrupt) else { return };
        // One MSI-X table entry (index 0) or one INTx line for every CQ.
        listen(vector, self, u32::MAX);
        let mode = if msix {
            Interrupts::Each(Messages)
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
    hal::device::after_read();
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
        && flush(disk))
}

pub(super) fn before_start() {}

/// The controller slot is independent of the number of the disk. This
/// controller is probed after the MMIO boot disk, which has number 0.
pub(super) fn disk_number(_place: usize) -> Result<u8, &'static str> {
    use crate::drivers::storage::{blockdev, has_io_override};
    if crate::drivers::arm::blk::capacity() == 0 {
        return Ok(0);
    }
    (1..12).find(|&id| blockdev::find_device(id, None).is_none() && !has_io_override(id)).ok_or("no unused disk number")
}
