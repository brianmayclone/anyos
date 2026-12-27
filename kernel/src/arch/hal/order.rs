//! Order between atomic operations and ordinary memory accesses, where a
//! processor needs more than the atomic operation itself.

/// Accesses that follow happen after the atomic changes and lock operations
/// before. x86-64 orders them with its locked instructions. On ARM64 a later
/// read may otherwise pass an earlier write.
#[inline(always)]
pub(crate) fn full_after_atomic() {
    #[cfg(target_arch = "aarch64")]
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
}
