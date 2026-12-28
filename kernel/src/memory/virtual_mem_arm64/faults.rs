//! Faults that a new page or a private copy resolves.

use super::*;

/// A write was refused, by a program or by the kernel. True if it can run
/// again: the page was clean, is private now, or another processor was faster.
pub fn handle_cow_fault(addr: u64, _may_enable_irqs: bool) -> bool {
    if addr >= USER_END {
        return false;
    }
    let virt = VirtAddr::new(addr & ADDR_MASK);
    match locked(|| write_fault_locked(virt)) {
        Some(old) => {
            release_user_frame(old);
            true
        }
        None => false,
    }
}

/// Returns the entry whose frame was replaced, 0 for none.
pub(super) fn write_fault_locked(virt: VirtAddr) -> Option<u64> {
    if open_for_write(virt.as_u64()) {
        return Some(0);
    }
    let entry = read_pte(virt);
    let required = PAGE_PRESENT | PAGE_USER | PTE_COW;
    if entry & (required | PTE_COW_READONLY | PTE_BORROWED) != required {
        return None;
    }
    let frame = entry & ADDR_MASK;
    match cow_slot(frame)?.load(Ordering::Acquire) {
        0 => None,
        1 => claim_exclusive_cow_locked(virt, entry).then_some(0),
        _ => {
            if let Some(separated) = forking::separate_child(virt, frame) {
                return (separated && claim_exclusive_cow_locked(virt, entry)).then_some(0);
            }
            // The reference to the old frame stays until nobody can read it
            // here any more. Every other owner may leave in the meantime.
            let copy = copy_private_frame(frame)?;
            let flags = entry & !(ADDR_MASK | PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING) | PAGE_WRITABLE;
            if !write_leaf_pte(virt, copy.as_u64() | flags) {
                physical::free_frame(copy);
                return None;
            }
            Some(entry)
        }
    }
}

/// Under the lock, a count of one means that only this entry owns the frame.
pub(super) fn claim_exclusive_cow_locked(virt: VirtAddr, entry: u64) -> bool {
    if entry & PTE_FILE_COW != 0 {
        file_cow::forget(entry & ADDR_MASK);
    }
    write_leaf_pte(virt, (entry | PAGE_WRITABLE) & !(PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING))
        && cow_refcount_release(entry & ADDR_MASK)
}

/// Make a page writable again that no other process shares any more.
pub fn try_reclaim_exclusive_cow(virt: VirtAddr) -> bool {
    if virt.as_u64() >= USER_END {
        return false;
    }
    locked(|| {
        let entry = read_pte(virt);
        let required = PAGE_PRESENT | PAGE_USER | PTE_COW;
        entry & (required | PTE_COW_READONLY | PTE_BORROWED) == required
            && cow_slot(entry & ADDR_MASK).is_some_and(|count| count.load(Ordering::Acquire) == 1)
            && claim_exclusive_cow_locked(virt, entry)
    })
}

/// Some(true) if this call added the page, Some(false) if it was there.
pub(super) fn demand_page(virt: VirtAddr, flags: u64, shared: Option<PhysAddr>) -> Option<bool> {
    locked(|| demand_page_locked(virt, flags, shared))
}

pub(super) fn demand_page_locked(virt: VirtAddr, flags: u64, shared: Option<PhysAddr>) -> Option<bool> {
    let entry = read_pte(virt);
    if entry != 0 {
        // Without the present flag it still owns a frame, as a guard page. A
        // page without access also faults as if it was missing, and stays so.
        return (entry & (PAGE_PRESENT | PTE_USER_NONE) == PAGE_PRESENT).then_some(false);
    }
    let addr = virt.as_u64();
    if let Some(frame) = shared {
        if !retain_shared_frame(frame) {
            return None;
        }
        let extra = if flags & PAGE_WRITABLE == 0 { PTE_SHARED_READONLY } else { 0 };
        if !map_locked(root(addr), addr, frame, flags | PTE_SHARED | extra) {
            release_shared_frame(frame);
            return None;
        }
        return Some(true);
    }
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    if !zero_frame(frame) || !map_locked(root(addr), addr, frame, flags) {
        physical::free_frame(frame);
        return None;
    }
    Some(true)
}
