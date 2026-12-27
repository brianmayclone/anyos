// Registers of another thread on ARM64, a part of threads.rs.

/// The layout of the registers there is still open.
fn context(_handle: u64, _set: bool, _buffer: u64) -> u64 {
    fail(50, 0) // ERROR_NOT_SUPPORTED
}

/// First instruction of a new thread, and what its start code finds at SP.
fn start_values(regs: &SyscallRegs) -> (u64, u64, u64) {
    (regs.r10, regs.r8, regs.r9)
}
