//! The real-time clock of the computer, a PL031.
//!
//! It counts the seconds since 1970 in UTC. QEMU virt has it at a fixed
//! address, in the same device mapping as the serial port.

const DATA: usize = 0xFFFF_0000_C000_0000 + 0x0901_0000;

/// Seconds since 1970 in UTC.
pub fn unix_secs() -> u64 {
    // SAFETY: the data register is mapped as device memory, and reading it has
    // no effect.
    unsafe { (DATA as *const u32).read_volatile() as u64 }
}
