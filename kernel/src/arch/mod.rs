//! Architecture-specific modules.
//!
//! Platform-agnostic code should use `arch::hal::*` instead of
//! directly referencing `arch::x86::*` or `arch::arm64::*`.

/// Items that only x86-64 has, such as the modules of its drivers: one place
/// instead of a condition on every line.
macro_rules! x86_only {
    ($($item:item)*) => { $(#[cfg(target_arch = "x86_64")] $item)* };
}
pub(crate) use x86_only;

#[cfg(target_arch = "x86_64")]
pub mod x86;

#[cfg(target_arch = "aarch64")]
pub mod arm64;

pub mod hal;
