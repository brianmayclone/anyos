//! Rights of the pages of a program.

use super::*;

/// Change the rights of existing pages: 1 read, 2 write, 4 code.
pub(crate) fn protect_user_pages(addr: u64, end: u64, prot: u64) -> bool {
    change_user_protection(addr, end, prot, false).1
}

/// Take the right to write from a shared mapping for ever, also after fork.
pub(crate) fn restrict_shared_user_pages(addr: u64, end: u64, prot: u64) -> bool {
    prot & 2 == 0 && change_user_protection(addr, end, prot, true).1
}

/// Returns whether any page changed and whether all of them were allowed to.
pub(super) fn change_user_protection(mut addr: u64, end: u64, prot: u64, restrict: bool) -> (bool, bool) {
    if addr & 4095 != 0 || addr >= end || end > USER_END {
        return (false, false);
    }
    let mut changed = false;
    while addr < end {
        let next = locked(|| {
            let slot = match slot(root(addr), addr) {
                Ok(slot) => slot,
                Err((_, shift)) => return Some(behind(addr, shift)),
            };
            // SAFETY: slot() found it in a live table.
            let old = unsafe { load_leaf(slot) };
            if old & PAGE_PRESENT == 0 {
                return Some(behind(addr, 12));
            }
            if old & (PAGE_USER | PTE_USER_NONE) == 0 || old & PTE_BORROWED != 0
                || (prot & 2 != 0 && old & PTE_SHARED_READONLY != 0)
            {
                return None;
            }
            let mut flags = if prot == 0 { PTE_USER_NONE } else { PAGE_USER };
            if prot & 4 == 0 {
                flags |= PAGE_NX;
            }
            if old & PTE_COW != 0 {
                if prot & 2 == 0 {
                    flags |= PTE_COW_READONLY;
                }
            } else if prot & 2 != 0 {
                flags |= PAGE_WRITABLE;
            }
            let mut mask = PAGE_USER | PAGE_WRITABLE | PAGE_NX | PTE_COW_READONLY | PTE_USER_NONE;
            if restrict {
                flags |= PTE_SHARED_READONLY;
                mask |= PTE_SHARED_READONLY;
            }
            if old & mask != flags {
                if !replace(slot, addr, old & !mask | flags) {
                    return None;
                }
                changed = true;
            }
            Some(behind(addr, 12))
        });
        let Some(next) = next else { return (changed, false) };
        addr = next;
    }
    (changed, true)
}

/// Let read-only pages of a shared object be copied on write.
pub(crate) fn privatize_shared_pages(addr: u64, end: u64) {
    const READONLY: u64 = PAGE_PRESENT | PTE_SHARED | PTE_SHARED_READONLY;
    for page in (addr..end).step_by(FRAME_SIZE) {
        locked(|| {
            let old = read_pte(VirtAddr::new(page));
            if old & (READONLY | PAGE_HUGE | PTE_BORROWED) == READONLY {
                let none = if old & PAGE_USER == 0 { PTE_COW_READONLY } else { 0 };
                let kept = old & !(PTE_SHARED | PTE_SHARED_READONLY | pte::soft::CLEAN);
                write_leaf_pte(VirtAddr::new(page), kept | PTE_COW | none);
            }
        })
    }
}

/// Whether a write is allowed, perhaps after a fault.
pub(crate) fn user_page_writable(addr: u64) -> bool {
    let entry = read_pte(VirtAddr::new(addr));
    entry & (PAGE_PRESENT | PAGE_USER) == PAGE_PRESENT | PAGE_USER
        && (entry & PAGE_WRITABLE != 0 || entry & (PTE_COW | PTE_COW_READONLY) == PTE_COW)
}

/// Whether an access succeeds right now without any page fault. A clean page
/// is marked as written for that.
pub(crate) fn user_page_present(addr: u64, write: bool) -> bool {
    if !write {
        return read_pte(VirtAddr::new(addr)) & (PAGE_PRESENT | PAGE_USER) == PAGE_PRESENT | PAGE_USER;
    }
    // The faulting code may hold the lock, so never wait for it.
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !try_lock_page_tables() {
        crate::arch::hal::restore_interrupt_state(saved);
        return false;
    }
    let ready = open_for_write(addr);
    unlock_page_table_mutation(saved);
    ready
}

/// Under the lock: make sure that a write needs no fault. False if it would.
pub(super) fn open_for_write(addr: u64) -> bool {
    let required = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
    let entry = read_pte(VirtAddr::new(addr));
    entry & (required | PAGE_HUGE) == required
        && (entry & pte::soft::CLEAN == 0 || write_leaf_pte(VirtAddr::new(addr), entry & !pte::soft::CLEAN))
}

/// Copy to a program only if no fault is possible. Never waits.
pub(crate) fn try_copy_to_resident_user(ptr: u64, data: &[u8]) -> bool {
    if ptr == 0 || data.is_empty() || data.len() > FRAME_SIZE || ptr > USER_END - data.len() as u64 {
        return false;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !try_lock_page_tables() {
        crate::arch::hal::restore_interrupt_state(saved);
        return false;
    }
    let ready = ((ptr & !4095)..ptr + data.len() as u64).step_by(FRAME_SIZE).all(open_for_write);
    if ready {
        // SAFETY: all pages can be written, and nobody can change that now.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len()) };
    }
    unlock_page_table_mutation(saved);
    ready
}
