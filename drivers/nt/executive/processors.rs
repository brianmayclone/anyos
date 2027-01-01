// SPDX-License-Identifier: MIT
//! The legacy queries describe group zero of the same virtual topology as
//! KeQueryActiveProcessorCountEx. The driver gate has no offline processors.
use super::kernel;

pub(super) extern "win64" fn maximum() -> u32 {
    kernel::processors(0)
}

pub(super) extern "win64" fn active() -> u64 {
    // Processor indices are consecutive. A full affinity mask has no bit 64.
    1u64.checked_shl(maximum()).unwrap_or(0).wrapping_sub(1)
}
