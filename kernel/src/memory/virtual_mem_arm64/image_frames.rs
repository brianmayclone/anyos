//! Pages of program images that several processes share.

use super::*;

/// Map `count` adopted frames copy-on-write and not executable. Returns
/// the number of pages mapped, short of `count` if memory runs out.
pub(crate) fn map_image_frames(pd: PhysAddr, start: u64, frame: impl Fn(usize) -> PhysAddr, count: u64) -> u64 {
    for i in 0..count {
        let shared = frame(i as usize);
        // With too many references the page gets its own frame.
        let (frame, flags) = if cow_refcount_inc_for_fork(shared.as_u64()) {
            (shared, PTE_COW)
        } else if let Some(copy) = copy_private_frame(shared.as_u64()) {
            (copy, PAGE_WRITABLE)
        } else {
            return i;
        };
        let flags = flags | PAGE_USER | PAGE_NX;
        if !map_page_in_pd(pd, VirtAddr::new(start + i * FRAME_SIZE as u64), frame, flags) {
            release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
            return i;
        }
    }
    count
}

/// Undo a partial map_image_frames(). The process never ran with it.
pub(crate) fn unmap_image_frames(pd: PhysAddr, start: u64, count: u64) {
    for i in 0..count {
        let (entry, _) = locked(|| take_locked(pd.as_u64(), start + i * FRAME_SIZE as u64));
        release_user_frame(entry);
    }
}
