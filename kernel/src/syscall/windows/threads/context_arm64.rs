// Registers of another thread on ARM64, a part of threads.rs.

/// The layout of the registers there is still open.
fn context(_handle: u64, _set: bool, _buffer: u64) -> u64 {
    fail(50, 0) // ERROR_NOT_SUPPORTED
}

/// First instruction of a new thread, and X0 and X30, which it takes from
/// the top of its stack.
fn start_values(regs: &SyscallRegs) -> (u64, u64, u64) {
    (regs.r8, regs.r9, regs.r10)
}
