//! Which shared pages were written. The processor does not note it, so a clean
//! page refuses its first write.

use super::*;

/// Note that a page is not written, and return whether it was. The next write
/// on any processor is a fault that takes the note back. None without a page.
///
/// Only pages of shared mappings can be clean. Others always count as written.
pub fn clear_pte_dirty(virt: VirtAddr) -> Option<bool> {
    locked(|| {
        let entry = read_pte(virt);
        if entry & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
            return None;
        }
        let dirty = entry & pte::soft::CLEAN == 0;
        if dirty && entry & (PTE_SHARED | PTE_BORROWED | PTE_GUEST_RAM) == PTE_SHARED {
            write_leaf_pte(virt, entry | pte::soft::CLEAN);
        }
        Some(dirty)
    })
}

pub fn pte_is_dirty(virt: VirtAddr) -> Option<bool> {
    let entry = read_pte(virt);
    (entry & (PAGE_PRESENT | PAGE_HUGE) == PAGE_PRESENT).then_some(entry & pte::soft::CLEAN == 0)
}
