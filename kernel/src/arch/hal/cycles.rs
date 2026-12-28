//! The finest counter of the processor, for measurements in the log.

#[inline(always)]
pub(crate) fn now() -> u64 {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::x86::pit::rdtsc();
    #[cfg(target_arch = "aarch64")]
    {
        let count: u64;
        // SAFETY: reading the counter changes nothing.
        unsafe { core::arch::asm!("mrs {}, cntvct_el0", out(reg) count, options(nomem, nostack, preserves_flags)) };
        count
    }
}

/// Steps of `now` in a second.
#[inline(always)]
pub(crate) fn per_second() -> u64 {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::x86::pit::tsc_hz();
    #[cfg(target_arch = "aarch64")]
    {
        let rate: u64;
        // SAFETY: as above.
        unsafe { core::arch::asm!("mrs {}, cntfrq_el0", out(reg) rate, options(nomem, nostack, preserves_flags)) };
        rate
    }
}
