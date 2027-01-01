//! A placeholder owns the same VMA throughout splitting, replacement and
//! restoration. Only the reservation boundaries and fault policy change.
use super::{Arc, PhysAddr, Placeholder, Ranges, Region, SharedPages, SharedView, Vec, VMA_REGISTRY};

const PAGE: u64 = 4096;
const NOACCESS: u32 = 1;

pub(crate) fn reserve_placeholder(
    pd: PhysAddr,
    preferred: Option<u64>,
    size: u64,
    narrow: bool,
    top_down: bool,
) -> Option<u64> {
    super::reserve_region(pd, preferred, size, NOACCESS, false, None, Placeholder::Vacant, narrow, top_down)
}

fn vacant(base: u64, end: u64) -> Region {
    Region {
        base,
        end,
        committed: Ranges::default(),
        releasing: false,
        discarding: Vec::new(),
        initial: NOACCESS,
        shared: None,
        placeholder: Placeholder::Vacant,
        changes: Vec::new(),
    }
}

pub(crate) fn replace_placeholder(
    pd: PhysAddr,
    base: u64,
    size: u64,
    protect: u32,
    commit: bool,
) -> bool {
    matches!(protect, 1 | 2 | 4 | 0x10 | 0x20 | 0x40)
        && replace(pd, base, size, protect, commit, None).is_some()
}

pub(crate) fn map_placeholder(
    pd: PhysAddr,
    base: u64,
    size: u64,
    pages: Arc<SharedPages>,
    offset: u64,
    writable: bool,
) -> Option<u64> {
    let count = pages.pages.lock().count;
    let last = usize::try_from(offset.checked_add(size)? / PAGE).ok()?;
    if offset % PAGE != 0 || last > count {
        return None;
    }
    let view = SharedView { pages, offset: (offset / PAGE) as usize };
    replace(pd, base, size, if writable { 4 } else { 2 }, false, Some(view))
}

fn replace(
    pd: PhysAddr,
    base: u64,
    size: u64,
    protect: u32,
    commit: bool,
    shared: Option<SharedView>,
) -> Option<u64> {
    let end = base.checked_add(size)?;
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let i = proc.reservations.partition_point(|r| r.base < base);
    let r = proc.reservations.get_mut(i)?;
    if r.base != base || r.end != end || r.releasing || r.placeholder != Placeholder::Vacant {
        return None;
    }
    if commit {
        if !proc.usage.allows(size) || !r.committed.insert(base, end) {
            return None;
        }
        proc.usage.charge(size);
    }
    r.initial = protect;
    r.shared = shared;
    r.placeholder = Placeholder::Replaced;
    Some(base)
}

pub(crate) fn preserve_shared(pd: PhysAddr, base: u64) -> bool {
    super::release_inner(pd, base, true, Some(0))
}

pub(crate) fn free_placeholder(pd: PhysAddr, base: u64, size: u64, flags: u32) -> bool {
    if base % PAGE != 0 || size % PAGE != 0 {
        return false;
    }
    match flags {
        0x8002 => super::release_inner(pd, base, false, Some(size)),
        0x8001 => {
            let Some(end) = base.checked_add(size) else { return false };
            let mut reg = VMA_REGISTRY.lock();
            let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
            coalesce(&mut proc.reservations, base, end)
        }
        _ => false,
    }
}

// The caller holds the registry lock and has checked that the region is a
// live placeholder. Reserve space for both possible fragments before editing.
pub(super) fn split(regions: &mut Vec<Region>, i: usize, base: u64, size: u64) -> bool {
    let Some(end) = base.checked_add(size) else { return false };
    let (lo, hi) = (regions[i].base, regions[i].end);
    if size == 0 || base < lo || end > hi || (base == lo && end == hi) {
        return false;
    }
    if regions.try_reserve((lo < base) as usize + (end < hi) as usize).is_err() {
        return false;
    }
    regions[i] = vacant(base, end);
    if end < hi {
        regions.insert(i + 1, vacant(end, hi));
    }
    if lo < base {
        regions.insert(i, vacant(lo, base));
    }
    true
}

fn coalesce(regions: &mut Vec<Region>, base: u64, end: u64) -> bool {
    let first = regions.partition_point(|r| r.base < base);
    let limit = regions.partition_point(|r| r.base < end);
    if limit <= first + 1 {
        return false;
    }
    let mut at = base;
    for r in &regions[first..limit] {
        if r.base != at || r.releasing || r.placeholder != Placeholder::Vacant {
            return false;
        }
        at = r.end;
    }
    if at != end {
        return false;
    }
    regions.drain(first + 1..limit);
    regions[first].end = end;
    true
}

// Faults remain blocked by releasing until shootdown has completed. Drop
// the last section reference outside the registry, as in free_region64.
pub(super) fn restore(pd: PhysAddr, base: u64, end: u64) -> bool {
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
    let Some(r) = proc.reservations.iter_mut().find(|r| {
        r.base == base && r.end == end && r.releasing && r.placeholder == Placeholder::Replaced
    }) else {
        return false;
    };
    #[cfg(target_arch = "x86_64")]
    proc.swap.discard(base, end);
    let retired = core::mem::replace(r, vacant(base, end));
    drop(reg);
    drop(retired);
    true
}

#[cfg(target_arch = "x86_64")]
impl SharedPages {
    /// Wrap an existing pagefile section without copying or changing its
    /// contents. Page::drop unwinds all retained frames on partial failure.
    pub(crate) fn from_frames(frames: &[PhysAddr]) -> Option<Arc<Self>> {
        let pages = Self::new((frames.len() as u64).checked_mul(PAGE)?)?;
        // Each piece may allocate metadata. Re-enable interrupts between
        // pieces, before the finished view becomes visible to other threads.
        for (piece, frames) in frames.chunks(super::PIECE).enumerate() {
            let mut state = pages.pages.lock();
            for (index, &frame) in frames.iter().enumerate() {
                let entry = state.entry(piece * super::PIECE + index)?;
                if !crate::memory::virtual_mem::retain_shared_frame(frame) {
                    return None;
                }
                *entry = super::Page::Resident(frame);
            }
        }
        Some(pages)
    }
}
