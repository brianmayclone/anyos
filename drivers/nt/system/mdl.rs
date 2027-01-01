// SPDX-License-Identifier: MIT
//! CPU views of NT memory descriptor lists.
use super::field;

pub(crate) unsafe extern "win64" fn mapped_address(mdl: *const u8, mode: u8) -> u64 {
    // A program could not use an address of the kernel.
    if mode != 0 {
        crate::serial_println!("NT driver: a memory list for a program refused");
        return 0;
    }
    mdl.add(0x18).cast::<u64>().read()
}
pub(crate) unsafe extern "win64" fn range_map(_range: u64, _tag: u32, mdl: *const u8, _cache: u32) -> u64 {
    field(mdl, 0x18)
}

/// Both map calls above borrow MappedSystemVa. Neither creates a CPU view
/// to tear down. In particular IoFreeMdl owns the register mapping from
/// MmAllocateMdlForIoSpace. The card's DMA references have their own lifetime.
pub(super) extern "win64" fn unmap(_address: u64, _mdl: *const u8) {}

/// MmProbeAndLockPages describes already resident kernel pages. It takes
/// no page pins. An MDL flag alone cannot establish ownership: the WDDM
/// engine, for example, supplies locked page lists with no CPU mapping.
pub(super) extern "win64" fn unlock(_mdl: *const u8) {}
