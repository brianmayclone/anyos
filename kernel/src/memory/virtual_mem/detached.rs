//! Page tables that were taken out of an address space, until every processor
//! has forgotten them.
//!
//! An empty table leaves its parent entry under PAGE_TABLE_LOCK. The notice to
//! the other processors follows after the lock was released. In between, one
//! of them may still reach the old table: through its recursive address or
//! through a cached parent entry. If it entered a page there, the page would
//! be gone with the notice. So whoever takes the lock after such a removal
//! first drops the translations of its own processor.

use super::*;
use crate::arch::x86::smp;

/// Counts removals. Zero until the first one, long after the start of all processors.
static REMOVALS: AtomicU64 = AtomicU64::new(0);
/// The count at which each processor last dropped its translations.
static SEEN: [AtomicU64; smp::MAX_CPUS] = [const { AtomicU64::new(0) }; smp::MAX_CPUS];

/// Tables were just taken out. The caller holds PAGE_TABLE_LOCK and has
/// invalidated its own translations of them.
pub(super) fn announce() {
    let count = REMOVALS.load(Ordering::Relaxed) + 1;
    REMOVALS.store(count, Ordering::Relaxed);
    SEEN[smp::current_cpu_id() as usize].store(count, Ordering::Relaxed);
    if pcid_enabled() {
        // Without PCID, a switch to this address space loads CR3 anyway.
        smp::pcid_mark_flush_pending_all_cpus(current_pcid());
    }
}

/// The caller has just taken PAGE_TABLE_LOCK, with interrupts off.
#[inline]
pub(super) fn forget() {
    let count = REMOVALS.load(Ordering::Relaxed);
    if count == 0 {
        return;
    }
    let seen = &SEEN[smp::current_cpu_id() as usize];
    if seen.load(Ordering::Relaxed) != count {
        seen.store(count, Ordering::Relaxed);
        let cr3 = current_cr3();
        // SAFETY: loads the value that is already there.
        unsafe { asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags)) };
    }
}

/// The kernel found no page at a user address. Whether there is one after all,
/// which this processor missed because of an old table. It then sees the page
/// from now on. Never waits long: the lock may belong to the faulting code.
pub(crate) fn present_after_all(addr: u64, write: bool) -> bool {
    if addr >= 1 << 47 {
        return false;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let locked = (0..1 << 16).any(|_| {
        let free = try_lock_page_tables();
        if !free {
            core::hint::spin_loop();
        }
        free
    });
    if !locked {
        crate::arch::hal::restore_interrupt_state(saved);
        return false;
    }
    let present = user_page_present(addr, write);
    if present {
        // SAFETY: drops translations only, those of the levels above as well.
        unsafe { asm!("invlpg [{}]", in(reg) addr, options(nostack, preserves_flags)) };
    }
    unlock_page_table_mutation(saved);
    present
}
