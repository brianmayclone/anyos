//! Copy-on-write faults while another thread of the program forks.
//!
//! fork() write-protects the pages of the parent table by table and flushes
//! the TLBs once at the end. Until then a sibling thread can still write
//! through an old translation. If a fault gave the parent a new frame in the
//! meantime, such a write would go to the old one and be lost.
//!
//! The child does not run yet. Therefore it gets the copy, and the parent
//! keeps the frame to which old translations refer.
use super::*;

/// Parent and child page directory of each running fork. Changed under
/// PAGE_TABLE_LOCK only. A parent has at most one entry, so that a page that
/// was writable before the fork has exactly two references.
static FORKS: [(AtomicU64, AtomicU64); 64] = [const { (AtomicU64::new(0), AtomicU64::new(0)) }; 64];

/// Wait for other forks of the same program, then announce this one.
pub(super) fn begin(parent: PhysAddr, child: PhysAddr) {
    loop {
        let saved = lock_page_table_mutation();
        let running = FORKS.iter().any(|f| f.0.load(Ordering::Relaxed) == parent.as_u64());
        let free = FORKS.iter().find(|f| f.0.load(Ordering::Relaxed) == 0);
        if let (false, Some(entry)) = (running, free) {
            entry.1.store(child.as_u64(), Ordering::Relaxed);
            entry.0.store(parent.as_u64(), Ordering::Relaxed);
            unlock_page_table_mutation(saved);
            return;
        }
        unlock_page_table_mutation(saved);
        crate::task::scheduler::schedule();
    }
}

/// The fork has flushed all translations, or one of the address spaces ends:
/// a thread can be killed in the middle of a fork.
pub(super) fn end(directory: PhysAddr) {
    let saved = lock_page_table_mutation();
    for entry in &FORKS {
        let pair = (entry.0.load(Ordering::Relaxed), entry.1.load(Ordering::Relaxed));
        if pair.0 != 0 && (pair.0 == directory.as_u64() || pair.1 == directory.as_u64()) {
            entry.0.store(0, Ordering::Relaxed);
        }
    }
    unlock_page_table_mutation(saved);
}

fn leaf(directory: u64, virt: VirtAddr) -> Option<*mut u64> {
    let mut table = physmap::phys_to_virt(PhysAddr::new(directory))?.cast::<u64>();
    for shift in [39, 30, 21] {
        let entry = unsafe { table.add((virt.as_u64() >> shift & 511) as usize).read_volatile() };
        if entry & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
            return None;
        }
        table = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?.cast();
    }
    Some(unsafe { table.add((virt.as_u64() >> 12 & 511) as usize) })
}

/// Give the child of a running fork its own copy of this frame. Afterwards
/// the current program is the only owner. The caller holds PAGE_TABLE_LOCK.
/// None: no such fork, or it has not shared this page.
pub(super) fn separate_child(virt: VirtAddr, frame: u64) -> Option<bool> {
    let parent = current_cr3() & ADDR_MASK;
    let fork = FORKS.iter().find(|f| f.0.load(Ordering::Relaxed) == parent)?;
    let slot = leaf(fork.1.load(Ordering::Relaxed), virt)?;
    let pte = unsafe { slot.read_volatile() };
    if pte & (PAGE_PRESENT | PTE_COW | PTE_COW_READONLY) != PAGE_PRESENT | PTE_COW
        || pte & ADDR_MASK != frame
        || cow_slot(frame)?.load(Ordering::Acquire) != 2
    {
        return None;
    }
    let Some(copy) = copy_private_frame(frame) else { return Some(false) };
    let flags = pte & !(ADDR_MASK | PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING) | PAGE_WRITABLE;
    unsafe { slot.write_volatile(copy.as_u64() | flags) };
    cow_refcount_release(frame);
    Some(true)
}
