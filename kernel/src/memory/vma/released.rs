//! Small ranges that a program with several threads has given back.
//!
//! Their frames and addresses may only get a new use when no processor knows
//! them any more. Waiting for all of them takes far longer than the rest of a
//! release, so many ranges share one notice. Until then they belong to nobody:
//! an access fails, and `settle` ends the wait for a range that is asked for.
use super::{free_region64, PhysAddr, VMA_REGISTRY};
use crate::memory::{address::VirtAddr, virtual_mem, virtual_mem::foreign};
use alloc::{sync::Arc, vec::Vec};

/// The most that waits in one process.
const RANGES: usize = virtual_mem::RELEASE_RANGES;
const FRAMES: usize = 512;
/// Larger ranges are not kept waiting.
const PAGES: usize = 64;
const SIZE: u64 = 1 << 20;

#[derive(Default)]
struct Batch {
    ranges: Vec<(u64, u64)>,
    /// Page table entries that led to the frames.
    entries: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Released {
    waiting: Batch,
    /// What threads finish right now. It stays here until the notice has
    /// arrived, in case such a thread is ended before.
    finishing: Vec<Arc<Batch>>,
}

impl Batch {
    fn overlaps(&self, start: u64, end: u64) -> bool {
        self.ranges.iter().any(|&(lo, hi)| lo < end && start < hi)
    }
}

impl Released {
    fn take(&mut self) -> Option<Arc<Batch>> {
        self.finishing.try_reserve(1).ok()?;
        let batch = Arc::new(core::mem::take(&mut self.waiting));
        self.finishing.push(batch.clone());
        Some(batch)
    }

    /// The process has ended and no processor uses its address space.
    pub(super) fn give_back(&self) {
        for batch in self.finishing.iter().map(|batch| &**batch).chain([&self.waiting]) {
            virtual_mem::release_user_frames(&batch.entries);
        }
    }

    /// Ranges that a child process must not take over.
    pub(super) fn ranges(&self) -> Vec<(u64, u64)> {
        self.finishing.iter().map(|batch| &**batch).chain([&self.waiting])
            .flat_map(|batch| batch.ranges.iter().copied()).collect()
    }
}

/// Is a release of this size worth waiting for others?
pub(super) fn small(size: u64, committed: u64) -> bool {
    size <= SIZE && committed <= (PAGES * 4096) as u64 && crate::task::scheduler::has_live_pd_siblings()
}

/// Remove the pages of a range that is closed for faults. False without
/// memory for the list. Then nothing has happened.
pub(super) fn postpone(pd: PhysAddr, base: u64, end: u64, committed: &[(u64, u64)]) -> bool {
    {
        let mut reg = VMA_REGISTRY.lock();
        let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
        let waiting = &mut proc.released.waiting;
        if waiting.entries.try_reserve(FRAMES + PAGES).is_err() || waiting.ranges.try_reserve(RANGES).is_err() {
            return false;
        }
    }
    let (mut taken, mut count) = ([0u64; PAGES], 0);
    for &(start, end) in committed {
        let mut addr = start;
        while addr < end {
            let (entry, next) = virtual_mem::take_page_and_next(VirtAddr::new(addr));
            addr = next;
            if entry & 1 != 0 {
                taken[count] = entry;
                count += 1;
            }
        }
    }
    crate::task::scheduler::adjust_current_user_pages(-(count as i32));
    let (listed, full) = {
        let mut reg = VMA_REGISTRY.lock();
        let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return true };
        let waiting = &mut proc.released.waiting;
        // Other threads may have used the room, or taken the lists away.
        let listed = waiting.entries.try_reserve(count).is_ok() && waiting.ranges.try_reserve(1).is_ok();
        if listed {
            waiting.entries.extend_from_slice(&taken[..count]);
            waiting.ranges.push((base, end));
        }
        let full = waiting.ranges.len() >= RANGES || waiting.entries.len() >= FRAMES;
        (listed, if listed && full { proc.released.take() } else { None })
    };
    if let Some(batch) = full {
        finish(pd, &batch);
    }
    if !listed {
        virtual_mem::finish_release(&[(base, end)]);
        virtual_mem::release_user_frames(&taken[..count]);
        free_region64(pd, base, end - base);
    }
    true
}

fn finish(pd: PhysAddr, batch: &Arc<Batch>) {
    if foreign::is_foreign(pd) {
        crate::arch::x86::smp::flush_every_address_space();
    } else {
        for part in batch.ranges.chunks(RANGES) {
            virtual_mem::finish_release(part);
        }
    }
    for &(start, end) in &batch.ranges {
        free_region64(pd, start, end - start);
    }
    let mine = {
        let mut reg = VMA_REGISTRY.lock();
        reg.iter_mut().find(|p| p.pd == pd).is_some_and(|proc| {
            let list = &mut proc.released.finishing;
            let at = list.iter().position(|other| Arc::ptr_eq(other, batch));
            at.map(|at| list.swap_remove(at)).is_some()
        })
    };
    if mine {
        virtual_mem::release_user_frames(&batch.entries);
    }
}

/// Before somebody asks what is at these addresses, or wants to have them:
/// complete the releases there.
pub(crate) fn settle(pd: PhysAddr, start: u64, end: u64) {
    loop {
        let batch = {
            let mut reg = VMA_REGISTRY.lock();
            let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return };
            let list = &mut proc.released;
            if list.waiting.overlaps(start, end) {
                let Some(batch) = list.take() else { return };
                Some(batch)
            } else if list.finishing.iter().any(|batch| batch.overlaps(start, end)) {
                None
            } else {
                return;
            }
        };
        match batch {
            Some(batch) => finish(pd, &batch),
            None => crate::task::scheduler::schedule(),
        }
    }
}
