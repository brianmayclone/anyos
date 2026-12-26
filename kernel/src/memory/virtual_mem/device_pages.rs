//! Take a range of a graphics card's window out of a program for good, so
//! that the window can hold memory of another program afterwards.
//!
//! These pages exist once: fork skips them, mremap copies their contents,
//! mprotect leaves them alone, and `virt_to_phys` does not
//! give out their addresses. Finding all of them where they were put is
//! therefore proof that no other translation is left. `exchange_window` moves
//! them within the program, there is still one of each.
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

/// Let two ranges of the current program change places: one shows the window
/// from `phys` on, the other is private memory of the program. False, and
/// nothing has changed, if the pages are of another kind. The frames stay with
/// their entries, so that each is still given back as what it is.
/// Shared memory takes part if nobody else has it. `of_file`: a file in memory
/// may have it as well, which then keeps the old contents until the pages are
/// back.
/// Call without locks.
pub(crate) fn exchange_window(at: u64, memory: u64, phys: u64, bytes: u64, of_file: bool) -> bool {
    let owners = 1 + of_file as u8;
    /// One page table at a time, others get the lock in between.
    const STEP: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    let inside = |start: u64| start != 0 && start.checked_add(bytes).is_some_and(|end| end <= 1 << 47);
    if bytes == 0 || (at | memory | phys | bytes) & 4095 != 0 || at.abs_diff(memory) < bytes || !inside(at) || !inside(memory) {
        return false;
    }
    let mut done = 0;
    while done < bytes && exchange_some(at + done, memory + done, phys + done, STEP.min(bytes - done), owners) {
        done += STEP.min(bytes - done);
    }
    let all = done == bytes;
    while !all && done != 0 {
        done -= STEP;
        // Fails only if the program changes its mappings at the same time.
        // Then the window is not found where it was, see `take_window`.
        exchange_some(at + done, memory + done, phys + done, STEP, owners);
    }
    flush_user_translations();
    all
}

fn exchange_some(a: u64, b: u64, phys: u64, bytes: u64, owners: u8) -> bool {
    const PRIVATE: u64 = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
    const OTHER: u64 = PAGE_HUGE | PTE_BORROWED | PTE_PRIVATE_DEVICE | PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING
        | PTE_GUEST_RAM | PTE_USER_NONE;
    let window = |pte: u64, offset: u64| {
        pte & (PAGE_PRESENT | PTE_PRIVATE_DEVICE) == PAGE_PRESENT | PTE_PRIVATE_DEVICE && pte & ADDR_MASK == phys + offset
    };
    let private = |pte: u64| pte & (PRIVATE | OTHER) == PRIVATE;
    let alone = |pte: u64| pte & PTE_SHARED == 0 || cow_slot(pte & ADDR_MASK).is_none_or(|n| n.load(Ordering::Acquire) <= owners);
    let entry = |address: u64| match user_walk(VirtAddr::new(address)) {
        Some((pte, 12, (_, Some(slot)))) => Some((pte, slot)),
        _ => None,
    };
    let saved = lock_page_table_mutation();
    for start in [a, b] {
        blocks::split(VirtAddr::new(start));
        blocks::split(VirtAddr::new(start + bytes - 1));
    }
    let fits = |to_window: bool| (0..bytes).step_by(FRAME_SIZE).all(|offset| {
        let (Some((x, _)), Some((y, _))) = (entry(a + offset), entry(b + offset)) else { return false };
        if to_window { window(x, offset) && private(y) && alone(y) } else { private(x) && window(y, offset) }
    });
    let valid = fits(true) || fits(false);
    if valid {
        for offset in (0..bytes).step_by(FRAME_SIZE) {
            if let (Some((x, to_x)), Some((y, to_y))) = (entry(a + offset), entry(b + offset)) {
                // SAFETY: live tables of this address space, checked above under the same lock.
                unsafe {
                    to_x.write_volatile(y);
                    to_y.write_volatile(x);
                }
            }
        }
    }
    unlock_page_table_mutation(saved);
    valid
}
