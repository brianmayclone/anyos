//! Copy-on-write faults while another thread of the program forks.
//!
//! fork() write-protects the pages of the parent table by table and flushes
//! the TLBs once at the end. Until then a sibling thread can still write
//! through an old translation. If a fault gave the parent a new frame in the
//! meantime, such a write would go to the old one and be lost.
//!
//! In user mode the thread waits for the end of the fork. The kernel may hold
//! locks when it writes to a user buffer and cannot wait. The child does not
//! run yet. Therefore it gets the copy, and the parent keeps the frame to
//! which old translations refer.
use super::*;
use core::sync::atomic::AtomicU32;

/// Parent and child page directory of each running fork. Changed under
/// PAGE_TABLE_LOCK only. A parent has at most one entry, so that a page that
/// was writable before the fork has exactly two references.
static FORKS: [(AtomicU64, AtomicU64); 64] = [const { (AtomicU64::new(0), AtomicU64::new(0)) }; 64];

/// Number of entries in use, so that nobody searches without a fork.
static RUNNING: AtomicU32 = AtomicU32::new(0);
/// Changes of the memory layout in progress, by a hash of the page directory.
static CHANGES: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];

fn changes(directory: u64) -> &'static AtomicU32 {
    &CHANGES[(directory >> 12) as usize % CHANGES.len()]
}

/// Let the other side finish. A mere yield is not enough: the thread stays
/// ready, and with a higher priority it would keep the processor from the
/// thread for which it waits.
fn pause() {
    crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
}

/// Is another thread copying this address space?
fn running(directory: u64) -> bool {
    RUNNING.load(Ordering::SeqCst) != 0
        && FORKS.iter().any(|f| f.0.load(Ordering::SeqCst) == directory)
}

pub(crate) fn is_forking(directory: PhysAddr) -> bool {
    running(directory.as_u64())
}

/// Keeps the address space of the caller as it is while a fork copies it.
/// The child must see one moment: a later write of another thread never
/// without the earlier ones. Until this value is dropped, user page faults
/// and layout changes of the other threads wait.
pub struct ForkGate(PhysAddr);

impl ForkGate {
    pub fn close(parent: PhysAddr) -> Self {
        begin(parent, PhysAddr::new(0));
        // A page or mapping that appears halfway would be missing in the
        // child. The limit is for a thread that died within such a change.
        let start = crate::arch::hal::timer_current_ticks();
        while changes(parent.as_u64()).load(Ordering::SeqCst) != 0
            && crate::arch::hal::timer_current_ticks().wrapping_sub(start) < 200
        {
            pause();
        }
        Self(parent)
    }
}

impl Drop for ForkGate {
    fn drop(&mut self) {
        end(self.0);
    }
}

/// A change of the memory layout. A fork begins before or after it.
pub struct LayoutChange(u64);

impl LayoutChange {
    /// None while a fork runs.
    fn try_begin(directory: u64) -> Option<Self> {
        changes(directory).fetch_add(1, Ordering::SeqCst);
        let change = Self(directory);
        (!running(directory)).then_some(change)
    }

    /// For system calls, before they take any lock.
    pub fn begin() -> Option<Self> {
        let directory = current_cr3() & ADDR_MASK;
        loop {
            if let Some(change) = Self::try_begin(directory) {
                return Some(change);
            }
            if crate::task::scheduler::user_retirement_requested() {
                return None;
            }
            pause();
        }
    }

    /// For page faults in user mode, with interrupts disabled. After waiting
    /// the result is None: the instruction must run again.
    pub fn for_user_fault() -> Option<Self> {
        let directory = current_cr3() & ADDR_MASK;
        if let Some(change) = Self::try_begin(directory) {
            return Some(change);
        }
        crate::arch::hal::enable_interrupts();
        while running(directory) {
            crate::task::scheduler::stop_retired_user_thread();
            pause();
        }
        crate::arch::hal::disable_interrupts();
        None
    }
}

impl Drop for LayoutChange {
    fn drop(&mut self) {
        changes(self.0).fetch_sub(1, Ordering::SeqCst);
    }
}

/// Name the child of the announced fork. True if there was no announcement
/// and the caller must end the fork.
pub(super) fn attach(parent: PhysAddr, child: PhysAddr) -> bool {
    let saved = lock_page_table_mutation();
    let entry = FORKS.iter().find(|f| f.0.load(Ordering::Relaxed) == parent.as_u64());
    if let Some(entry) = entry {
        entry.1.store(child.as_u64(), Ordering::Relaxed);
    }
    unlock_page_table_mutation(saved);
    if entry.is_none() {
        begin(parent, child);
    }
    entry.is_none()
}

/// Wait for other forks of the same program, then announce this one.
fn begin(parent: PhysAddr, child: PhysAddr) {
    loop {
        let saved = lock_page_table_mutation();
        let running = FORKS.iter().any(|f| f.0.load(Ordering::Relaxed) == parent.as_u64());
        let free = FORKS.iter().find(|f| f.0.load(Ordering::Relaxed) == 0);
        if let (false, Some(entry)) = (running, free) {
            entry.1.store(child.as_u64(), Ordering::Relaxed);
            entry.0.store(parent.as_u64(), Ordering::SeqCst);
            RUNNING.fetch_add(1, Ordering::SeqCst);
            unlock_page_table_mutation(saved);
            return;
        }
        unlock_page_table_mutation(saved);
        pause();
    }
}

/// The fork has flushed all translations, or one of the address spaces ends:
/// a thread can be killed in the middle of a fork.
pub(super) fn end(directory: PhysAddr) {
    let saved = lock_page_table_mutation();
    for entry in &FORKS {
        let pair = (entry.0.load(Ordering::Relaxed), entry.1.load(Ordering::Relaxed));
        if pair.0 != 0 && (pair.0 == directory.as_u64() || pair.1 == directory.as_u64()) {
            entry.0.store(0, Ordering::SeqCst);
            RUNNING.fetch_sub(1, Ordering::SeqCst);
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
    let child = fork.1.load(Ordering::Relaxed);
    let slot = (child != 0).then(|| leaf(child, virt))??;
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
