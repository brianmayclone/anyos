//! SVM exception intercept policy.

// Guest page faults, #UD and #GP are part of normal kernel execution (lazy
// page mapping, CPU feature probes, etc.). They must reach the guest IDT.
// Intercept only a double fault to preserve diagnostics on a failed boot.
pub(super) const FATAL_INTERCEPTS: u32 = 1 << 8;

pub(super) fn is_exception_exit(exit_code: u64) -> bool {
    (0x40..=0x5f).contains(&exit_code)
}

pub(super) fn vector(exit_code: u64) -> u8 {
    (exit_code - 0x40) as u8
}
