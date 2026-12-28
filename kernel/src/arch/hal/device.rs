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

/// Integers that a register of a device can hold.
pub(crate) trait Register: Copy {
    /// # Safety
    /// `from` must be a mapped register of a device.
    unsafe fn load(from: *const Self) -> Self;
    /// # Safety
    /// `to` must be a mapped register of a device.
    unsafe fn store(to: *mut Self, value: Self);
}

/// A hypervisor that emulates a device learns from the processor only what a
/// plain load or store did. An access that also advances the address, or that
/// loads into the zero register, cannot be emulated on every hypervisor, and the
/// compiler is free to choose both for a volatile access.
macro_rules! register {
    ($type:ty, $load:literal, $store:literal) => {
        impl Register for $type {
            #[inline(always)]
            unsafe fn load(from: *const Self) -> Self {
                #[cfg(target_arch = "x86_64")]
                return from.read_volatile();
                #[cfg(target_arch = "aarch64")]
                {
                    let value: Self;
                    core::arch::asm!($load, out(reg) value, in(reg) from, options(nostack, preserves_flags));
                    value
                }
            }
            #[inline(always)]
            unsafe fn store(to: *mut Self, value: Self) {
                #[cfg(target_arch = "x86_64")]
                to.write_volatile(value);
                #[cfg(target_arch = "aarch64")]
                core::arch::asm!($store, in(reg) value, in(reg) to, options(nostack, preserves_flags));
            }
        }
    };
}
register!(u8, "ldrb {:w}, [{}]", "strb {:w}, [{}]");
register!(u16, "ldrh {:w}, [{}]", "strh {:w}, [{}]");
register!(u32, "ldr {:w}, [{}]", "str {:w}, [{}]");
register!(u64, "ldr {}, [{}]", "str {}, [{}]");

/// Read a register of a device. Happens even if nobody uses the value.
///
/// # Safety
/// `register` must be a mapped register of a device.
#[inline(always)]
pub(crate) unsafe fn read_register<T: Register>(register: *const T) -> T {
    T::load(register)
}

/// Write a register of a device.
///
/// # Safety
/// `register` must be a mapped register of a device.
#[inline(always)]
pub(crate) unsafe fn write_register<T: Register>(register: *mut T, value: T) {
    T::store(register, value)
}
