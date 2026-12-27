//! What NVMe on x86-64 does in another way than on ARM64, see `arm.rs`.
use super::*;

pub(super) type Messages = crate::drivers::pci_msix::Msix;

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
}
