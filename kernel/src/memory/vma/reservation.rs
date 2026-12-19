//! Anonymous reservations with separate commit and release lifetimes.
//! Keep allocation boundaries even when the main VMA map merges neighbors.
use super::{PhysAddr, Ranges, MMAP64_BASE, MMAP64_LIMIT, VMA_REGISTRY};

#[derive(Clone)]
pub(super) struct Region {
    pub(super) base: u64,
    pub(super) end: u64,
    pub(super) committed: Ranges,
    pub(super) releasing: bool,
    pub(super) initial: u32,
}

pub(crate) fn reserve(
    pd: PhysAddr,
    preferred: Option<u64>,
    size: u64,
    initial: u32,
    commit: bool,
) -> Option<u64> {
    if size == 0 || size & 4095 != 0 {
        return None;
    }
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let base = if let Some(base) = preferred {
        let end = base.checked_add(size)?;
        if base < MMAP64_BASE || base & 0xffff != 0 || end > MMAP64_LIMIT {
            return None;
        }
        // Never replace an existing mapping. The VMA insertion below
        // also rejects a reservation with no physical pages yet.
        #[cfg(target_arch = "x86_64")]
        if crate::memory::virtual_mem::first_occupied_user_page(base, end) != end {
            return None;
        }
        base
    } else {
        let padded = size.checked_add(0xf000)?;
        let start = proc
            .vmas
            .gap(proc.mmap64_hint, padded, MMAP64_LIMIT)
            .or_else(|| proc.vmas.gap(MMAP64_BASE, padded, MMAP64_LIMIT))?;
        (start + 0xffff) & !0xffff
    };
    let end = base + size;
    let mut committed = Ranges::default();
    if commit && !committed.insert(base, end) {
        return None;
    }
    proc.reservations.try_reserve(1).ok()?;
    if !proc.vmas.insert(base, end) {
        return None;
    }
    let i = proc.reservations.partition_point(|r| r.base < base);
    proc.reservations.insert(
        i,
        Region {
            base,
            end,
            committed,
            releasing: false,
            initial,
        },
    );
    if preferred.is_none() {
        proc.mmap64_hint = end;
    }
    Some(base)
}

pub(crate) fn commit(pd: PhysAddr, start: u64, end: u64) -> bool {
    if start >= end || (start | end) & 4095 != 0 {
        return false;
    }
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else {
        return false;
    };
    let Some(r) = proc
        .reservations
        .iter_mut()
        .find(|r| r.base <= start && end <= r.end)
    else {
        return false;
    };
    if r.releasing || r.committed.0.try_reserve(2).is_err() {
        return false;
    }
    // A repeat or overlapping commit preserves already resident frames.
    r.committed.remove(start, end);
    r.committed.insert(start, end)
}

pub(crate) fn query(pd: PhysAddr, page: u64) -> Option<(u64, u64, u32, bool)> {
    let reg = VMA_REGISTRY.lock();
    let proc = reg.iter().find(|p| p.pd == pd)?;
    let r = proc
        .reservations
        .iter()
        .find(|r| r.base <= page && page < r.end && !r.releasing)?;
    let (end, committed) = match r.committed.next(page) {
        Some((lo, hi)) if lo <= page => (hi, true),
        Some((lo, _)) => (lo, false),
        None => (r.end, false),
    };
    Some((r.base, end, r.initial, committed))
}

pub(crate) fn release(pd: PhysAddr, base: u64) -> bool {
    let (end, ranges) = {
        let mut reg = VMA_REGISTRY.lock();
        let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else {
            return false;
        };
        let Some(r) = proc
            .reservations
            .iter_mut()
            .find(|r| r.base == base && !r.releasing)
        else {
            return false;
        };
        r.releasing = true;
        (r.end, core::mem::take(&mut r.committed))
    };
    // Faults and recommits are blocked until the last frame is unmapped.
    // Avoid walking the uncommitted part of large sparse reservations.
    for (lo, hi) in ranges.0 {
        let freed = crate::syscall::handlers::discard_process_pages(lo, hi);
        crate::task::scheduler::adjust_current_user_pages(-freed);
    }
    super::free_region64(pd, base, end - base);
    true
}
