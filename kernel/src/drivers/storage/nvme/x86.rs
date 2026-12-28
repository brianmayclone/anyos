//! What NVMe on x86-64 does in another way than on ARM64, see `arm.rs`.
use super::*;
use crate::drivers::pci::{pci_config_read32, pci_config_write32};
use crate::drivers::{pci_msi, pci_msix::Msix};

pub(super) type Messages = Msix;

/// A single message is open from the start.
pub(super) const SINGLE_AT_START: u64 = REG_INTMC;

/// For the log
pub(super) const EACH: &str = "an interrupt each";

#[inline(always)]
pub(super) fn map_registers(_pci: Option<&PciDevice>, phys: u64, pages: usize) -> Result<u64, &'static str> {
    virtual_mem::map_mmio(PhysAddr::new(phys), pages).map(|v| v.as_u64()).ok_or("no room for registers")
}

#[inline(always)]
pub(super) fn processors() -> usize {
    crate::arch::x86::smp::expected_cpus()
}

#[inline(always)]
pub(super) fn usable(_cap: u64, _entries: u16) -> bool {
    true
}

#[inline(always)]
pub(super) fn spread(messages: &mut Messages) {
    messages.spread(crate::arch::x86::smp::lapic_id_for_cpu);
}

impl Drive {
    #[inline(always)]
    pub(super) fn queues_ready(&self) {}
    #[inline(always)]
    pub(super) fn mask_before_close(&self) {}

    /// Ask for interrupts. The drive must stand or have no queues yet.
    pub(super) fn enable_interrupts(&'static self, pci: &PciDevice) {
        let found = if let Some(msix) = Msix::new(pci, self.queues.len(), interrupt) {
            let count = msix.vectors().count();
            for (i, vector) in msix.vectors().enumerate() {
                // Queues share a vector if there are fewer.
                let queue = if count == self.queues.len() { i as u32 } else { u32::MAX };
                listen(vector, self, queue);
            }
            Interrupts::Each(msix)
        } else if let Some(vector) = pci_msi::enable_msi(pci) {
            pci_msi::register_msi_handler(vector, interrupt);
            listen(vector, self, u32::MAX);
            self.write32(REG_INTMC, u32::MAX);
            Interrupts::Single
        } else {
            return;
        };
        *self.interrupts.lock() = found;
    }
}

/// Before the drives start again after sleep
pub(super) fn before_start() {
    crate::drivers::storage::vmd::resume();
}

/// The first drive has number 0.
#[inline(always)]
pub(super) fn disk_number(place: usize) -> Result<u8, &'static str> {
    if place == 0 {
        return Ok(0);
    }
    crate::drivers::storage::ahci::hotplug::next_disk_id().ok_or("no unused disk number")
}

/// Initialize NVMe controller from PCI probe. Called by HAL.
pub fn init_and_register(pci: &PciDevice) {
    // BAR0 = MMIO registers
    let bar0 = pci.bars[0];
    if bar0 & 1 != 0 {
        crate::serial_println!("NVMe: BAR0 is I/O port (expected MMIO)");
        return;
    }
    let high = if bar0 & 6 == 4 { u64::from(pci.bars[1]) << 32 } else { 0 };
    let registers = high | u64::from(bar0 & !0xF);
    if registers == 0 {
        crate::serial_println!("NVMe: BAR0 is zero, cannot initialize");
        return;
    }
    // Enable PCI bus mastering + memory
    let cmd = pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x06);
    attach_with(registers, Some(pci));
}

/// Start the drive whose registers are at this address. The device decodes
/// memory and may use it already. Behind such a controller the interrupts of
/// the drive are out of reach.
pub(in crate::drivers::storage) fn attach(registers: u64) {
    attach_with(registers, None);
}

fn attach_with(registers: u64, pci: Option<&PciDevice>) {
    if let Err(why) = try_attach(registers, pci) {
        crate::serial_println!("NVMe: {}", why);
    }
}

/// Probe: initialize NVMe and return a HAL driver.
pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    init_and_register(pci);
    crate::drivers::storage::create_hal_driver("NVMe Controller")
}
