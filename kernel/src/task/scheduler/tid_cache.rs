//! Scheduler-local TID hints. The scheduler lock serializes access.
//! Entries are never authoritative: a hit must match the live thread table.
use alloc::vec::Vec;
use core::cell::Cell;

const SLOTS: usize = 1024;
const PROBES: usize = 4;

pub(super) struct TidCache {
    slots: Vec<Cell<(u32, u32)>>,
}

impl TidCache {
    pub(super) fn new() -> Self {
        Self {
            slots: alloc::vec![Cell::new((0, 0)); SLOTS],
        }
    }

    #[inline]
    fn base(tid: u32) -> usize {
        let mixed = tid ^ (tid >> SLOTS.trailing_zeros());
        (mixed.wrapping_mul(2654435761) as usize) & (SLOTS - 1)
    }

    #[inline]
    pub(super) fn find<T>(&self, threads: &[T], tid: u32, id: impl Fn(&T) -> u32) -> Option<usize> {
        if tid == 0 {
            return None;
        }
        let base = Self::base(tid);
        let mut vacant = None;
        for offset in 0..PROBES {
            let slot = (base + offset) & (SLOTS - 1);
            let (cached, index) = self.slots[slot].get();
            if cached == tid {
                let idx = index as usize;
                if threads.get(idx).is_some_and(|t| id(t) == tid) {
                    return Some(idx);
                }
                self.slots[slot].set((0, 0));
                vacant = Some(slot);
                break;
            }
            // Removing a thread may have left a hole before another hit.
            if cached == 0 && vacant.is_none() {
                vacant = Some(slot);
            }
        }
        let idx = threads.iter().position(|t| id(t) == tid)?;
        let slot = vacant.unwrap_or((base + PROBES - 1) & (SLOTS - 1));
        self.slots[slot].set((tid, idx as u32));
        Some(idx)
    }

    fn update_cached(&self, tid: u32, value: (u32, u32)) {
        let base = Self::base(tid);
        for offset in 0..PROBES {
            let slot = &self.slots[(base + offset) & (SLOTS - 1)];
            if slot.get().0 == tid {
                slot.set(value);
                break;
            }
        }
    }

    pub(super) fn swap_removed(&self, removed: u32, moved: Option<u32>, idx: usize) {
        self.update_cached(removed, (0, 0));
        if let Some(tid) = moved {
            self.update_cached(tid, (tid, idx as u32));
        }
    }
}
