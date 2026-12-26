//! Page tables of an address space other than the current one.
//!
//! The caller holds the VMA registry, whose entry disappears before the page
//! tables do. This keeps the address space alive, and matches the lock order
//! of a page fault: registry, then page tables.

use super::*;

/// Is `pd` a different address space than the active one?
pub(crate) fn is_foreign(pd: PhysAddr) -> bool {
    current_cr3() & ADDR_MASK != pd.as_u64()
}

/// Run `f` on the page tables of `pd`. Interrupts stay off, so that nothing
/// saves the borrowed page table as the one of the current thread.
pub(super) fn attached<R>(pd: PhysAddr, f: impl FnOnce() -> R) -> R {
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let own = current_cr3();
    crate::arch::hal::switch_page_table(pd.as_u64());
    let result = f();
    crate::arch::hal::switch_page_table(own);
    crate::arch::hal::restore_interrupt_state(saved);
    result
}

/// Page table entry of a user address, 0 for none.
pub(crate) fn entry(pd: PhysAddr, page: u64) -> u64 {
    attached(pd, || read_pte(VirtAddr::new(page)))
}

pub(crate) fn first_occupied(pd: PhysAddr, start: u64, end: u64) -> u64 {
    attached(pd, || first_occupied_user_page(start, end))
}

/// Like `protect_user_pages`.
pub(crate) fn protect(pd: PhysAddr, start: u64, end: u64, prot: u64) -> bool {
    let (changed, allowed) = attached(pd, || change_user_protection(start, end, prot, false));
    if changed {
        crate::arch::x86::smp::flush_every_address_space();
    }
    allowed
}

/// Install the page a fault at `page` would install.
pub(super) fn demand(pd: PhysAddr, page: VirtAddr, flags: u64, shared: Option<PhysAddr>) -> Option<bool> {
    attached(pd, || demand_page(page, flags, shared))
}

/// Remove all pages of a range and return their number. Empty page tables
/// stay until the process ends.
pub(crate) fn discard(pd: PhysAddr, start: u64, end: u64) -> i32 {
    let (mut addr, mut freed) = (start, 0);
    while addr < end {
        let (mut taken, mut count) = ([0u64; 64], 0);
        attached(pd, || {
            for _ in 0..256 {
                if addr >= end || count == taken.len() {
                    break;
                }
                let (pte, next) = take_page_and_next(VirtAddr::new(addr));
                addr = next;
                if pte & PAGE_PRESENT != 0 {
                    taken[count] = pte;
                    count += 1;
                }
            }
        });
        if count != 0 {
            // Nobody may still reach a frame when it gets a new owner.
            crate::arch::x86::smp::flush_every_address_space();
            release_user_frames(&taken[..count]);
            freed += count as i32;
        }
    }
    freed
}

/// Is this entry read-only only until the first write makes a private copy?
pub(crate) fn copies_on_write(entry: u64) -> bool {
    entry & (PTE_COW | PTE_COW_READONLY) == PTE_COW
}
