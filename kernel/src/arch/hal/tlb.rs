//! Old translations on other processors.
//!
//! x86-64 has to ask every processor. On ARM64 the flush of one reaches all.

/// No processor uses an old translation of any program when this returns.
#[inline(always)]
pub(crate) fn flush_every_address_space() {
    #[cfg(target_arch = "x86_64")]
    super::super::x86::smp::flush_every_address_space();
    #[cfg(target_arch = "aarch64")]
    super::super::arm64::mmu::flush_tlb_all();
}

/// Other processors forget the pages of this program before they run it again.
#[inline(always)]
pub(crate) fn forget_program_elsewhere(id: u16) {
    #[cfg(target_arch = "x86_64")]
    super::super::x86::smp::pcid_mark_flush_pending_all_cpus(id);
    #[cfg(target_arch = "aarch64")]
    let _ = id;
}

/// Answer a processor that waits for a flush, while interrupts are off.
#[inline(always)]
pub(crate) fn answer_flush() {
    #[cfg(target_arch = "x86_64")]
    super::super::x86::smp::poll_tlb_shootdown();
}
