// SPDX-License-Identifier: MIT
//! Changed pages of shared file mappings, for the write-back to the file.
//!
//! Another thread can unmap such a page at any time and map something else
//! there. The caller therefore holds the registry of mappings and has found
//! the page in it: a page leaves the page tables before its mapping leaves the
//! registry, and nothing new comes to the address before that. So an entry
//! that is present here still belongs to the mapping.

use super::*;

const PAGE_DIRTY: u64 = 1 << 6;

/// Call `f` with the slot and the value of a present page of the program,
/// also of one that it has closed for itself.
fn with_page<T>(page: u64, f: impl FnOnce(&AtomicU64, u64) -> T) -> Option<T> {
    let saved = lock_page_table_mutation();
    let result = match user_walk(VirtAddr::new(page)) {
        Some((pte, 12, (_, Some(slot))))
            if pte & PAGE_PRESENT != 0 && pte & (PAGE_USER | PTE_USER_NONE) != 0
                && pte & (PTE_BORROWED | PTE_PRIVATE_DEVICE) == 0 =>
        {
            // SAFETY: a slot in a table of the active address space. The lock
            // keeps the table. Processors set bits in it at any time.
            Some(f(unsafe { AtomicU64::from_ptr(slot) }, pte))
        }
        _ => None,
    };
    unlock_page_table_mutation(saved);
    result
}

/// Note the page as unchanged. Tells whether it was changed, None if it is
/// gone. Stores are only noted again after a flush of the translations.
pub(crate) fn clean(page: u64) -> Option<bool> {
    with_page(page, |slot, _| slot.fetch_and(!PAGE_DIRTY, Ordering::AcqRel) & PAGE_DIRTY != 0)
}

/// Note the page as changed again, because its contents were not written.
pub(crate) fn mark(page: u64) {
    let _ = with_page(page, |slot, _| slot.fetch_or(PAGE_DIRTY, Ordering::AcqRel));
}

/// Copy the start of the page. False if it is gone.
pub(crate) fn copy(page: u64, out: &mut [u8]) -> bool {
    let len = out.len().min(FRAME_SIZE);
    with_page(page, |_, pte| {
        let Some(from) = physmap::phys_to_virt(PhysAddr::new(pte & ADDR_MASK)) else { return false };
        // SAFETY: the frame is mapped while the lock is held, and len is at
        // most its size. Programs may store into it meanwhile.
        unsafe { core::ptr::copy_nonoverlapping(from as *const u8, out.as_mut_ptr(), len) };
        true
    }) == Some(true)
}
