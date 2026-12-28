//! Copies of shared memory for ARM64.

// Like rep movsb in the parent, access shared memory without forming Rust references.
// Byte accesses allow unaligned ranges. Order the copy against surrounding
// shared-memory accesses. The copy itself is not atomic.
pub(super) unsafe fn copy_shared(from: *const u8, to: *mut u8, len: usize) {
    core::arch::asm!(
        "cbz {len}, 3f",
        "dmb ish",
        "2:",
        "ldrb {byte:w}, [{src}], #1",
        "strb {byte:w}, [{dst}], #1",
        "sub {len}, {len}, #1",
        "cbnz {len}, 2b",
        "dmb ish",
        "3:",
        src = inout(reg) from => _,
        dst = inout(reg) to => _,
        len = inout(reg) len => _,
        byte = out(reg) _,
        options(nostack, preserves_flags),
    );
}
