// SPDX-License-Identifier: MIT
//! Graphics memory for Windows display drivers (WDDM 2, GpuMmu model).
//!
//! Only bookkeeping: nothing here calls a driver, locks or touches hardware. The
//! caller carries out what comes back, so it holds no lock during a driver call.
//! After Microsoft's public description of the display driver interfaces.
extern crate alloc;

pub mod abi;
pub mod heap;
pub mod paging;
pub mod residency;
pub mod space;
pub mod tables;

pub const PAGE: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A size, address or alignment that no driver or program may ask for.
    Invalid,
    /// The range is taken, or not what the caller believes it is.
    Conflict,
    NoSpace,
}

pub type Result<T> = core::result::Result<T, Error>;

/// Rounds up. None if the result does not fit.
pub(crate) fn up(value: u64, align: u64) -> Option<u64> {
    debug_assert!(align.is_power_of_two());
    Some(value.checked_add(align - 1)? & !(align - 1))
}
