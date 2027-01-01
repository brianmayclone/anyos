//! Separate display ownership and 3D rendering. Selection affects the calling
//! address space only and must precede plugin initialization and submission.
pub use libgpu_abi::adapter::*;
use libsyscall::{syscall3, SYS_GPU_3D_QUERY};

pub fn get(index: u16) -> Option<AdapterInfo> {
    let mut entry = AdapterInfo::default();
    let size = core::mem::size_of::<AdapterInfo>() as u64;
    let query = QUERY | ((index as u32) << 16);
    let bytes = syscall3(
        SYS_GPU_3D_QUERY,
        query as u64,
        &mut entry as *mut _ as u64,
        size,
    );
    (bytes == size).then_some(entry)
}

/// Whether the card of this program belongs to a virtual machine and its host
/// does the work for Vulkan.
pub fn in_virtual_card() -> bool {
    // Only there once that renderer has answered. Otherwise another one does the work.
    const DEVICES: u64 = 7;
    let mut devices = [0u8; 256];
    syscall3(SYS_GPU_3D_QUERY, DEVICES, devices.as_mut_ptr() as u64, 256) != 0
}

/// None restores automatic routing. Selecting a display-only framebuffer
/// keeps that process on the local software fallback.
pub fn select(bdf: Option<u16>) -> bool {
    syscall3(
        SYS_GPU_3D_QUERY,
        SELECT as u64,
        bdf.map_or(AUTO, u32::from) as u64,
        0,
    ) == 1
}

/// The card of the signed-in user, `pack`ed, or zero for the automatic choice.
/// Only the compositor may do this.
pub fn prefer(wanted: u64) -> bool {
    syscall3(SYS_GPU_3D_QUERY, PREFER as u64, wanted, 0) == 1
}

/// Last reason for falling back to CPU rendering on the Intel boot display.
pub fn intel_fallback(buf: &mut [u8]) -> Option<&str> {
    let len = syscall3(SYS_GPU_3D_QUERY, INTEL_FALLBACK as u64,
                       buf.as_mut_ptr() as u64, buf.len() as u64);
    if len == 0 { return None; }
    core::str::from_utf8(buf.get(..len as usize)?).ok()
}

pub fn stats(bdf: u16) -> Option<Stats> {
    let mut entry = Stats::default();
    let size = core::mem::size_of::<Stats>() as u64;
    let query = STATS | ((bdf as u32) << 16);
    let bytes = syscall3(
        SYS_GPU_3D_QUERY,
        query as u64,
        &mut entry as *mut _ as u64,
        size,
    );
    (bytes == size).then_some(entry)
}
