//! Take a range of a graphics card's window out of a program for good, so
//! that the window can hold memory of another program afterwards.
//!
//! These pages exist once: fork skips them, mremap copies their contents,
//! mprotect and page exchange leave them alone, and `virt_to_phys` does not
//! give out their addresses. Finding all of them where they were put is
//! therefore proof that no other translation is left.
use super::*;
use alloc::vec::Vec;

/// Separate pieces that one call reports.
const PIECES: usize = 64;

/// Remove the pages at `at` in the current program that still show the window
/// from `phys` on. True if that were all of them and no processor uses one of
/// them any more. False if one was missing, for example because the program
/// has unmapped a part itself. The others are gone even then, and the caller
/// must keep this part of the window reserved until the program has ended.
/// The pieces, start and length, are the addresses where pages were found.
/// The caller frees them. Anything else there belongs to somebody else.
/// Call without locks.
pub(crate) fn take_window(at: u64, phys: u64, bytes: u64) -> (bool, Vec<(u64, u64)>) {
    const TABLE: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    if bytes == 0 || (at | phys | bytes) & 4095 != 0 || at.checked_add(bytes).is_none_or(|end| end > 1 << 47) {
        return (false, Vec::new());
    }
    let mut pieces: Vec<(u64, u64)> = Vec::with_capacity(PIECES);
    let mut found = 0;
    let mut offset = 0;
    while offset < bytes {
        // Let others at the lock between two page tables.
        let end = bytes.min((at + offset & !(TABLE - 1)) + TABLE - at);
        let saved = lock_page_table_mutation();
        while offset < end {
            if let Some((pte, 12, (_, Some(slot)))) = user_walk(VirtAddr::new(at + offset)) {
                if pte & PTE_PRIVATE_DEVICE != 0 && pte & ADDR_MASK == phys + offset {
                    // SAFETY: a live table of this address space, stable under the lock.
                    unsafe { slot.write_volatile(0) };
                    found += FRAME_SIZE as u64;
                    let room = pieces.len() < PIECES;
                    match pieces.last_mut() {
                        Some((start, length)) if *start + *length == at + offset => *length += FRAME_SIZE as u64,
                        // No allocation under the lock. What does not fit
                        // stays reserved, empty, until the program ends.
                        _ if room => pieces.push((at + offset, FRAME_SIZE as u64)),
                        _ => {}
                    }
                }
            }
            offset += FRAME_SIZE as u64;
        }
        unlock_page_table_mutation(saved);
    }
    if found != 0 {
        reclaim_empty_user_tables(VirtAddr::new(at), bytes, true);
    }
    (found == bytes, pieces)
}
