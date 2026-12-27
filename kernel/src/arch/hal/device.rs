//! Order between memory that a device reads or writes and its registers. x86-64
//! keeps it by itself. ARM64 needs a barrier, and the device lies outside of the
//! domain that the processors share. For devices whose memory access is coherent.

/// Everything written to memory so far is visible to the device before the
/// register write that follows.
#[inline(always)]
pub(crate) fn before_mmio() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: a barrier only orders accesses.
    unsafe {
        core::arch::asm!("dmb osh", options(nostack, preserves_flags))
    }
}

/// The device announced data, in a register or in memory. Reads that follow see
/// that data, on this processor and on others.
#[inline(always)]
pub(crate) fn after_read() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: a barrier only orders accesses.
    unsafe {
        core::arch::asm!("dmb oshld", options(nostack, preserves_flags))
    }
}
