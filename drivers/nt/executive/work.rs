// SPDX-License-Identifier: MIT
//! IO_WORKITEM is opaque to drivers. Both driver storage and the pool
//! allocation use this layout. Queues copy what they need out of it, see `system/work.rs`.

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Item {
    device: u64,
    routine: u64,
    argument: u64,
    reserved: u64,
}

pub(crate) extern "win64" fn size() -> u32 {
    core::mem::size_of::<Item>() as u32
}

pub(crate) unsafe extern "win64" fn initialize(device: u64, p: *mut u8) {
    p.cast::<Item>().write_unaligned(Item { device, ..Item::default() });
}

/// Only for a caller-owned item that is no longer queued. The caller
/// retains the storage and can initialize it again for a different device.
pub(crate) unsafe extern "win64" fn uninitialize(p: *mut u8) {
    p.cast::<Item>().write_unaligned(Item::default());
}
