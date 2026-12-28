//! The processor's cache and devices that write to memory past it. Before the
//! processor reads what such a device wrote, its own older copy has to go.
//! Memory that is only read loses nothing by that, changed lines are written back.
use super::cpuid::HAS_CLFLUSHOPT;
use core::sync::atomic::Ordering;

const LINE: usize = 64; // on every 64-bit processor

/// Takes a mapped range out of the caches of all processors.
///
/// # Safety
/// The whole range must be mapped.
pub unsafe fn flush(start: *const u8, bytes: usize) {
    use core::arch::asm;
    let lines = (0..bytes).step_by(LINE);
    if HAS_CLFLUSHOPT.load(Ordering::Relaxed) {
        for at in lines {
            asm!("clflushopt [{}]", in(reg) start.add(at), options(nostack, preserves_flags));
        }
    } else {
        for at in lines {
            asm!("clflush [{}]", in(reg) start.add(at), options(nostack, preserves_flags));
        }
    }
    asm!("mfence", options(nostack, preserves_flags));
}
