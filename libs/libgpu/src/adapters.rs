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
