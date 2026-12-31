//! Per-process Virtual Memory Area (VMA) registry.
//!
//! Track reservations separately from leaf permissions, file backing and
//! swap eligibility. Adjacent reservations can be coalesced, even when their
//! PTEs differ. Partial unmaps may later split them at any page boundary.

#[cfg(target_arch = "x86_64")]
use super::pager::SwapMap;
use crate::memory::address::PhysAddr;
use crate::memory::user_vmap::{MMAP64_BASE, MMAP_BASE, MMAP_LIMIT, PE32_BASE, PE32_LOW};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

mod pe32;
pub(crate) mod reservation;
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) mod section_test;
#[cfg(target_arch = "x86_64")]
pub(crate) mod released;
pub(crate) mod shared_files;
pub(crate) mod linux_maps;
#[cfg(target_arch = "x86_64")]
pub(crate) mod devices;
#[cfg(target_arch = "x86_64")]
pub(crate) mod lazy_files;

/// Work on this address space's diagnostic intervals only. Do not query
/// the scheduler or VFS or write to user buffers while holding this lock.
pub(crate) fn edit_maps(pd: PhysAddr, edit: impl FnOnce(&mut linux_maps::Maps)) {
    if let Some(proc) = VMA_REGISTRY.lock().iter_mut().find(|p| p.pd == pd) {
        edit(&mut proc.maps);
    }
}

/// Like `edit_maps`, for a program whose own allocations have no entry in the
/// Linux table. `reserved` tells whether the page belongs to one of them.
#[cfg(target_arch = "x86_64")]
pub(crate) fn with_area(pd: PhysAddr, addr: u64, f: impl FnOnce(&linux_maps::Maps, bool)) {
    let registry = VMA_REGISTRY.lock();
    if let Some(proc) = registry.iter().find(|p| p.pd == pd && !p.is_leaving(addr, addr + 1)) {
        f(&proc.maps, proc.vmas.contains(addr));
    }
}

/// Whether a virtual machine can use all of this memory as its RAM: writable,
/// and shared with others or the program's own, see `pin_guest_page`.
#[cfg(target_arch = "x86_64")]
pub(crate) fn is_guest_memory(pd: PhysAddr, start: u64, size: u64) -> bool {
    let (mut at, end) = (start, start + size);
    edit_maps(pd, |maps| {
        let first = maps.regions.partition_point(|m| m.end <= start);
        for m in &maps.regions[first..] {
            if at >= end || m.start > at || m.prot & 2 == 0 || !m.shared && m.is_file() {
                break;
            }
            at = m.end;
        }
    });
    at >= end
}

/// Best-effort crash annotation. Never wait for a lock, allocate, follow
/// user pointers, or log a full file path from a fault handler.
#[cfg(target_arch = "x86_64")]
pub(crate) fn fault_location(addr: u64, buf: &mut [u8]) -> Option<(&str, u64)> {
    let pd = PhysAddr::new(crate::memory::virtual_mem::current_cr3() & !4095);
    let registry = VMA_REGISTRY.try_lock()?;
    let proc = registry.iter().find(|p| p.pd == pd)?;
    let (name, offset) = proc.maps.file_at(addr)?;
    let n = name.len().min(buf.len());
    for (dst, src) in buf.iter_mut().zip(name.bytes()) {
        *dst = if src.is_ascii_graphic() { src } else { b'?' };
    }
    Some((core::str::from_utf8(&buf[..n]).ok()?, offset))
}

/// End (exclusive) of the native 64-bit high mmap region.
pub(crate) const MMAP64_LIMIT: u64 = 0x0000_4000_0000_0000;

/// Disjoint half-open intervals. Sequential allocations extend the last
/// interval in place. A fixed remap only touches the overlapping intervals,
/// avoiding a full linked-list rebuild under the global registry lock.
#[derive(Clone, Default)]
pub(super) struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    pub(super) fn contains(&self, addr: u64) -> bool {
        self.next(addr).is_some_and(|(lo, _)| lo <= addr)
    }

    pub(super) fn bytes(&self) -> u64 {
        self.0.iter().map(|&(lo, hi)| hi - lo).sum()
    }

    pub(super) fn next(&self, addr: u64) -> Option<(u64, u64)> {
        let i = self.0.partition_point(|&(_, end)| end <= addr);
        self.0.get(i).copied()
    }

    pub(super) fn insert(&mut self, start: u64, end: u64) -> bool {
        if start >= end {
            return false;
        }
        let i = self.0.partition_point(|&(_, hi)| hi <= start);
        if self.0.get(i).is_some_and(|&(lo, _)| lo < end) {
            return false;
        }
        let left = i > 0 && self.0[i - 1].1 == start;
        let right = self.0.get(i).is_some_and(|&(lo, _)| lo == end);
        match (left, right) {
            (true, true) => {
                let (_, hi) = self.0.remove(i);
                self.0[i - 1].1 = hi;
            }
            (true, false) => self.0[i - 1].1 = end,
            (false, true) => self.0[i].0 = start,
            (false, false) => {
                if self.0.try_reserve(1).is_err() {
                    return false;
                }
                self.0.insert(i, (start, end));
            }
        }
        true
    }

    pub(super) fn remove(&mut self, start: u64, end: u64) {
        let mut i = self.0.partition_point(|&(_, hi)| hi <= start);
        let mut j = self.0.partition_point(|&(lo, _)| lo < end);
        if i >= j {
            return;
        }
        if self.0[i].0 < start {
            let hi = self.0[i].1;
            self.0[i].1 = start;
            if hi > end {
                self.0.insert(i + 1, (end, hi));
                return;
            }
            i += 1;
        }
        if self.0[j - 1].1 > end {
            j -= 1;
            self.0[j].0 = end;
        }
        self.0.drain(i..j);
    }

    fn gap(&self, mut addr: u64, size: u64, limit: u64) -> Option<u64> {
        let first = self.0.partition_point(|&(_, hi)| hi <= addr);
        for &(lo, hi) in &self.0[first..] {
            if lo >= limit || lo.saturating_sub(addr) >= size {
                break;
            }
            addr = hi;
        }
        (addr.checked_add(size)? <= limit).then_some(addr)
    }

    /// Lowest free start on a boundary of `align`, a power of two.
    fn gap_on(&self, align: u64, mut addr: u64, size: u64, limit: u64) -> Option<u64> {
        loop {
            let found = self.gap(addr, size, limit)?;
            addr = found.next_multiple_of(align);
            if addr == found {
                return Some(addr);
            }
        }
    }

    /// Highest free start on a boundary of `align`, a power of two.
    fn gap_down(&self, low: u64, size: u64, mut limit: u64, align: u64) -> Option<u64> {
        let mut i = self.0.partition_point(|&(lo, _)| lo < limit);
        loop {
            let start = limit.checked_sub(size)? & !(align - 1);
            if start < low {
                return None;
            }
            if i == 0 || self.0[i - 1].1 <= start {
                return Some(start);
            }
            i -= 1;
            limit = self.0[i].0;
        }
    }
}

/// Per-process VMA state, identified by page directory physical address.
struct ProcessVmas {
    /// Page directory physical address (unique per process).
    pd: PhysAddr,
    /// All mmap regions, sorted by start address.
    vmas: Ranges,
    /// Ranges whose pages are being removed. They still occupy their
    /// addresses, but no fault may add a page to them.
    #[cfg(target_arch = "x86_64")]
    leaving: Vec<(u64, u64)>,
    reservations: Vec<reservation::Region>,
    #[cfg(target_arch = "x86_64")]
    released: released::Released,
    usage: reservation::Usage,
    maps: linux_maps::Maps,
    files: Vec<shared_files::Mapping>,
    #[cfg(target_arch = "x86_64")]
    tmpfs: Vec<TmpfsMapping>,
    #[cfg(target_arch = "x86_64")]
    devices: Vec<devices::Mapping>,
    #[cfg(target_arch = "x86_64")]
    lazy: lazy_files::Table,
    /// Bounds of the low mapping window.
    low: (u64, u64),
    /// Smallest PE32 mmap request known not to fit since the last unmap.
    pe32_miss: Option<u64>,
    pe32_reported: bool,
    /// Hint for next allocation search (replaces the old mmap_next bump pointer).
    mmap_hint: u64,
    /// Hint for native 64-bit high mmap allocations.
    mmap64_hint: u64,
    #[cfg(target_arch = "x86_64")]
    swap: SwapMap,
}

/// A PTE pins its frame, but the file's quota and mount writer also need
/// to survive close, unlink, fork, and partial unmaps. Keep a single file
/// reference for all remaining fragments of the original shared map.
#[cfg(target_arch = "x86_64")]
#[derive(Clone)]
struct TmpfsMapping {
    ranges: Ranges,
    _file: alloc::sync::Arc<crate::fs::vfs::tmpfs::Handle>,
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn pin_tmpfs(
    pd: PhysAddr, start: u64, end: u64, file: alloc::sync::Arc<crate::fs::vfs::tmpfs::Handle>,
) -> bool {
    let mut ranges = Ranges::default();
    if !ranges.insert(start, end) { return false; }
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
    if !proc.vmas.next(start).is_some_and(|(lo, hi)| lo <= start && end <= hi)
        || proc.tmpfs.try_reserve(1).is_err()
    {
        return false;
    }
    proc.tmpfs.push(TmpfsMapping { ranges, _file: file });
    true
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn overlaps_tmpfs(pd: PhysAddr, start: u64, end: u64) -> bool {
    let reg = VMA_REGISTRY.lock();
    reg.iter().find(|p| p.pd == pd).is_some_and(|p| p.tmpfs.iter().any(|m| {
        m.ranges.next(start).is_some_and(|(lo, _)| lo < end)
    }) || devices::overlaps(&p.devices, start, end))
}

/// Global registry of per-process VMA tables.
///
/// Typical system has <20 processes, so `Vec` with linear scan by PD address
/// is simpler and faster than a `BTreeMap<PhysAddr, _>`.
static VMA_REGISTRY: Spinlock<Vec<ProcessVmas>> = Spinlock::new(Vec::new());

// ─────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────

/// Create an empty VMA table for a new process.
///
/// Called from `load_and_run_with_args()` after the page directory is created.
/// `mmap_hint` includes ASLR randomization.
pub fn init_process(pd: PhysAddr, mmap_hint: u64) {
    init_process_in(pd, mmap_hint, (MMAP_BASE, MMAP_LIMIT));
}

/// Bounds of low mappings in this address space.
pub(crate) fn low_window(pd: PhysAddr) -> (u64, u64) {
    VMA_REGISTRY.lock().iter().find(|p| p.pd == pd).map_or((MMAP_BASE, MMAP_LIMIT), |p| p.low)
}

/// Create an empty VMA table whose low mappings stay inside `low`.
pub(crate) fn init_process_in(pd: PhysAddr, mmap_hint: u64, low: (u64, u64)) {
    let mut reg = VMA_REGISTRY.lock();
    // Guard: don't double-init (shouldn't happen, but be safe).
    if reg.iter().any(|p| p.pd == pd) {
        return;
    }
    reg.push(ProcessVmas {
        pd,
        vmas: Ranges::default(),
        #[cfg(target_arch = "x86_64")]
        leaving: Vec::new(),
        reservations: Vec::new(),
        #[cfg(target_arch = "x86_64")]
        released: Default::default(),
        usage: reservation::Usage::default(),
        maps: linux_maps::Maps::default(),
        files: Vec::new(),
        #[cfg(target_arch = "x86_64")]
        tmpfs: Vec::new(),
        #[cfg(target_arch = "x86_64")]
        devices: Vec::new(),
        #[cfg(target_arch = "x86_64")]
        lazy: Default::default(),
        low,
        pe32_miss: None,
        pe32_reported: false,
        mmap_hint: mmap_hint.max(low.0),
        mmap64_hint: MMAP64_BASE,
        #[cfg(target_arch = "x86_64")]
        swap: SwapMap::default(),
    });
}

/// Allocate a contiguous region of `size` bytes in the mmap address space.
///
/// Uses first-fit gap search starting from `mmap_hint`.  If no gap is found
/// beyond the hint, wraps around to `MMAP_BASE` for a second pass.
/// Returns the start address on success, or `None` if the address space is
/// truly exhausted.
pub fn alloc_region(pd: PhysAddr, size: u32) -> Option<u32> {
    alloc_region_in(pd, size as u64, false).and_then(|addr| u32::try_from(addr).ok())
}

/// Allocate a native 64-bit mapping above 4 GiB.
pub fn alloc_region64(pd: PhysAddr, size: u64) -> Option<u64> {
    alloc_region_in(pd, size, true)
}

/// Reserve a specific mmap range after the caller has unmapped any overlap.
pub fn alloc_fixed_region64(pd: PhysAddr, addr: u64, size: u64) -> bool {
    if size == 0 || (addr & 0xFFF) != 0 {
        return false;
    }
    let end = match addr.checked_add(size) {
        Some(end) => end,
        None => return false,
    };
    #[cfg(target_arch = "x86_64")]
    released::settle(pd, addr, end);
    let mut reg = VMA_REGISTRY.lock();
    let proc = match reg.iter_mut().find(|p| p.pd == pd) {
        Some(proc) => proc,
        None => return false,
    };
    let (base, limit) = if addr >= MMAP64_BASE { (MMAP64_BASE, MMAP64_LIMIT) } else { proc.low };
    if addr < base || end > limit {
        return false;
    }
    proc.vmas.insert(addr, end)
}

/// End of the range that MAP_32BIT promises.
pub const LOW_2G: u64 = 1 << 31;

/// Allocate in the low window, below 2 GiB.
pub fn alloc_low_2g(pd: PhysAddr, size: u64) -> Option<u64> {
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let addr = proc.vmas.gap(proc.low.0, size, proc.low.1.min(LOW_2G))?;
    proc.vmas.insert(addr, addr + size).then_some(addr)
}

/// Lowest free 64 KiB aligned range for an image, without reserving it.
#[cfg(target_arch = "x86_64")]
pub(crate) fn image_gap(pd: PhysAddr, from: u64, size: u64, limit: u64) -> Option<u64> {
    const ALIGN: u64 = 0x1_0000;
    let reg = VMA_REGISTRY.lock();
    let proc = reg.iter().find(|p| p.pd == pd)?;
    let mut addr = from.next_multiple_of(ALIGN);
    loop {
        let found = proc.vmas.gap(addr, size, limit)?;
        addr = found.next_multiple_of(ALIGN);
        if addr == found {
            return Some(addr);
        }
    }
}

const LARGE: u64 = 2 << 20;

fn alloc_region_in(pd: PhysAddr, size: u64, high: bool) -> Option<u64> {
    if size == 0 {
        return None;
    }
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let (base, limit, hint) = if high {
        (MMAP64_BASE, MMAP64_LIMIT, proc.mmap64_hint)
    } else {
        (proc.low.0, proc.low.1, proc.mmap_hint)
    };
    if !high && base == PE32_LOW {
        // Old programs rely on low addresses, as D3DX does with handles that
        // are negated pointers. Go above 2 GiB only when all below is taken,
        // and never let short-lived thread stacks move the search forward.
        // Inserting another mapping cannot make any of the three gaps larger.
        if proc.pe32_miss.is_some_and(|miss| size >= miss) {
            return None;
        }
        let Some(addr) = proc
            .vmas
            .gap(PE32_BASE, size, limit.min(LOW_2G))
            .or_else(|| proc.vmas.gap(PE32_LOW, size, limit.min(LOW_2G)))
            .or_else(|| proc.vmas.gap(PE32_BASE, size, limit))
        else {
            proc.pe32_miss = Some(size);
            if !proc.pe32_reported {
                proc.pe32_reported = true;
                let stats = pe32::occupancy(proc);
                drop(reg);
                stats.report(size);
            }
            return None;
        };
        return proc.vmas.insert(addr, addr + size).then_some(addr);
    }

    let hint = hint.clamp(base, limit);
    // Large requests start where a 2 MiB page can. There is plenty of room.
    let addr = (high && size >= LARGE)
        .then(|| proc.vmas.gap_on(LARGE, hint, size, limit))
        .flatten()
        .or_else(|| proc.vmas.gap(hint, size, limit))
        .or_else(|| proc.vmas.gap(base, size, limit))?;
    let end = addr + size;
    if !proc.vmas.insert(addr, end) {
        return None;
    }
    if high {
        proc.mmap64_hint = end;
    } else {
        proc.mmap_hint = end;
    }
    Some(addr)
}

#[cfg(target_arch = "x86_64")]
impl ProcessVmas {
    fn is_leaving(&self, start: u64, end: u64) -> bool {
        self.leaving.iter().any(|&(lo, hi)| lo < end && start < hi)
    }
}

/// Close a range for faults before its pages are removed. Otherwise a sibling
/// thread could add a page behind the removal, and that page would outlive the
/// mapping. `finish_unmap` gives the addresses back. False without memory.
#[cfg(target_arch = "x86_64")]
pub(crate) fn begin_unmap(pd: PhysAddr, start: u64, end: u64) -> bool {
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return true };
    if proc.leaving.try_reserve(1).is_err() {
        return false;
    }
    proc.leaving.push((start, end));
    true
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn finish_unmap(pd: PhysAddr, start: u64, end: u64) {
    free_range(pd, start, end - start, true);
}

/// Remove a VMA allocation, supporting partial unmaps (trim / hole-punch).
///
/// The physical page unmap + free is done by the caller (`sys_munmap`); this
/// function only updates the bookkeeping.
pub fn free_region(pd: PhysAddr, addr: u32, size: u32) {
    free_region64(pd, addr as u64, size as u64);
}

/// Remove a VMA allocation in either mmap region.
pub fn free_region64(pd: PhysAddr, addr: u64, size: u64) {
    free_range(pd, addr, size, false);
}

fn free_range(pd: PhysAddr, addr: u64, size: u64, _leaving: bool) {
    if size == 0 {
        return;
    }
    // Drop the last file reference only after releasing VMA_REGISTRY.
    #[cfg(target_arch = "x86_64")]
    let mut retired = Vec::new();
    #[cfg(target_arch = "x86_64")]
    let _areas;
    // The last view of a large section returns many frames. Other programs
    // must not wait for that at the registry.
    let mut views = Vec::new();
    let mut reg = VMA_REGISTRY.lock();
    let proc = match reg.iter_mut().find(|p| p.pd == pd) {
        Some(p) => p,
        None => return,
    };

    let Some(free_end) = addr.checked_add(size) else {
        return;
    };
    #[cfg(target_arch = "x86_64")]
    if _leaving {
        // Another thread may be removing the same range. It keeps its entry.
        if let Some(i) = proc.leaving.iter().position(|&range| range == (addr, free_end)) {
            proc.leaving.swap_remove(i);
        }
    }
    proc.reservations.retain_mut(|r| {
        if r.end <= addr || r.base >= free_end {
            return true;
        }
        proc.usage.forget(r);
        views.extend(r.take_view());
        false
    });
    proc.vmas.remove(addr, free_end);
    if addr < proc.low.1 && free_end > proc.low.0 {
        proc.pe32_miss = None;
    }
    proc.maps.remove(addr, free_end);
    shared_files::remove(&mut proc.files, addr, free_end);
    #[cfg(target_arch = "x86_64")]
    for i in (0..proc.tmpfs.len()).rev() {
        let ranges = &mut proc.tmpfs[i].ranges;
        ranges.remove(addr, free_end);
        if ranges.0.is_empty() {
            retired.push(proc.tmpfs.swap_remove(i));
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        _areas = devices::remove(&mut proc.devices, addr, free_end);
        proc.swap.discard(addr, free_end);
        proc.lazy.remove(addr, free_end);
    }
}

/// Memory of this program that its children do not get.
pub(crate) fn parent_only(pd: PhysAddr) -> Vec<(u64, u64)> {
    VMA_REGISTRY.lock().iter().find(|p| p.pd == pd).map(|p| p.maps.parent_only()).unwrap_or_default()
}

/// Deep-copy all VMAs from `src_pd` to `dst_pd` (fork).
///
/// The child inherits the same VMA layout and `mmap_hint` as the parent,
/// except for memory that the program keeps from its children.
pub fn clone_for_fork(src_pd: PhysAddr, dst_pd: PhysAddr) {
    let mut reg = VMA_REGISTRY.lock();
    // Find source and clone its data.
    let (cloned_vmas, files, hint, hint64) = match reg.iter().find(|p| p.pd == src_pd) {
        Some(src) => (src.vmas.clone(), src.files.clone(), src.mmap_hint, src.mmap64_hint),
        None => (Ranges::default(), Vec::new(), MMAP_BASE, MMAP64_BASE),
    };
    // Remove stale entry for dst_pd if one exists (shouldn't, but be safe).
    reg.retain(|p| p.pd != dst_pd);
    let child = ProcessVmas {
        pd: dst_pd,
        low: reg.iter().find(|p| p.pd == src_pd).map_or((MMAP_BASE, MMAP_LIMIT), |p| p.low),
        vmas: cloned_vmas,
        pe32_miss: None,
        pe32_reported: false,
        #[cfg(target_arch = "x86_64")]
        leaving: Vec::new(),
        usage: reg.iter().find(|p| p.pd == src_pd)
            .map(|p| p.usage.fork()).unwrap_or_default(),
        reservations: reg.iter().find(|p| p.pd == src_pd)
            .map(|p| p.reservations.clone()).unwrap_or_default(),
        #[cfg(target_arch = "x86_64")]
        released: Default::default(),
        maps: reg
            .iter()
            .find(|p| p.pd == src_pd)
            .map(|p| p.maps.clone())
            .unwrap_or_default(),
        files,
        #[cfg(target_arch = "x86_64")]
        tmpfs: reg.iter().find(|p| p.pd == src_pd).map(|p| p.tmpfs.clone()).unwrap_or_default(),
        #[cfg(target_arch = "x86_64")]
        devices: reg.iter().find(|p| p.pd == src_pd).map(|p| p.devices.clone()).unwrap_or_default(),
        #[cfg(target_arch = "x86_64")]
        lazy: reg.iter().find(|p| p.pd == src_pd).map(|p| p.lazy.clone()).unwrap_or_default(),
        mmap_hint: hint,
        mmap64_hint: hint64,
        #[cfg(target_arch = "x86_64")]
        swap: reg
            .iter_mut()
            .find(|p| p.pd == src_pd)
            .map(|p| p.swap.for_child(dst_pd))
            .unwrap_or_default(),
    };
    #[allow(unused_mut)]
    let mut absent = child.maps.parent_only();
    #[cfg(target_arch = "x86_64")]
    if let Some(parent) = reg.iter().find(|p| p.pd == src_pd) {
        // One of them may have got a new use already.
        absent.extend(parent.released.ranges().into_iter().filter(|range| {
            parent.reservations.iter().any(|r| r.releasing && r.base == range.0)
        }));
    }
    reg.push(child);
    drop(reg);
    for (start, end) in absent {
        free_region64(dst_pd, start, end - start);
    }
}

/// Remove the entire VMA table for a terminated process.
///
/// Called from `DEFERRED_PD_DESTROY` drain before `destroy_user_page_directory`.
pub fn destroy_process(pd: PhysAddr) {
    let mut reg = VMA_REGISTRY.lock();
    if let Some(i) = reg.iter().position(|p| p.pd == pd) {
        let retired = reg.swap_remove(i);
        drop(reg);
        #[cfg(target_arch = "x86_64")]
        retired.released.give_back();
        drop(retired);
    }
}

/// Keep the address space alive while `f` works on its page tables.
#[cfg(target_arch = "x86_64")]
pub(crate) fn with_space<R>(pd: PhysAddr, f: impl FnOnce() -> R) -> Option<R> {
    let reg = VMA_REGISTRY.lock();
    reg.iter().any(|p| p.pd == pd).then(f)
}

/// Keep swap metadata in the same lifetime and critical section as VMAs.
/// The callback can inspect metadata only, never issue I/O.
#[cfg(target_arch = "x86_64")]
pub(super) fn with_swap<R>(pd: PhysAddr, f: impl FnOnce(&mut SwapMap) -> R) -> Option<R> {
    let mut reg = VMA_REGISTRY.lock();
    Some(f(&mut reg.iter_mut().find(|p| p.pd == pd)?.swap))
}

/// The same to bring a page back, unless its range is being removed.
#[cfg(target_arch = "x86_64")]
pub(super) fn with_live_swap<R>(pd: PhysAddr, page: u64, f: impl FnOnce(&mut SwapMap) -> R) -> Option<R> {
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    (!proc.is_leaving(page, page + 1)).then(|| f(&mut proc.swap))
}

/// Read the current mmap_hint for a process (used by fork snapshot).
pub fn get_mmap_hint(pd: PhysAddr) -> u32 {
    let reg = VMA_REGISTRY.lock();
    reg.iter()
        .find(|p| p.pd == pd)
        .map_or(MMAP_BASE as u32, |p| p.mmap_hint as u32)
}

/// Reconsider a released low mapping on the next allocation. Updating the
/// hint under the registry lock preserves an earlier gap released by a peer.
/// This never changes ownership. Every search still consults the live VMAs.
pub(crate) fn reconsider_low_gap(pd: PhysAddr, addr: u32) {
    let mut reg = VMA_REGISTRY.lock();
    if let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) {
        proc.mmap_hint = proc.mmap_hint.min(u64::from(addr));
    }
}

/// Set the mmap_hint for a process (used after fork child setup).
pub fn set_mmap_hint(pd: PhysAddr, hint: u32) {
    let mut reg = VMA_REGISTRY.lock();
    if let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) {
        proc.mmap_hint = hint as u64;
    }
}

/// Keep the VMA live from the final check through demand-page installation.
/// Match the swap pager's lock order (registry, then page tables). No disk
/// or scheduler operations are allowed inside the callback.
#[cfg(target_arch = "x86_64")]
pub(super) fn with_live_mmap<T>(
    pd: PhysAddr,
    addr: u64,
    f: impl FnOnce(Option<u8>, Option<PhysAddr>) -> Option<T>,
) -> Option<T> {
    let mut reg = VMA_REGISTRY.lock();
    live_mmap(&mut reg, pd, addr, f)
}

/// The same for a page of private memory that a sibling thread gave back while
/// the kernel was about to use it. With `patient` the faulting code holds no
/// spinlock. Otherwise it might hold one that the owner of the registry waits
/// for, or the registry itself, so this gives up after a while.
#[cfg(target_arch = "x86_64")]
pub(super) fn with_returned_page<T>(
    pd: PhysAddr,
    addr: u64,
    patient: bool,
    f: impl FnOnce(Option<u8>, Option<PhysAddr>) -> Option<T>,
) -> Option<T> {
    let mut reg = if patient {
        VMA_REGISTRY.lock()
    } else {
        let cpu = crate::arch::hal::cpu_id() as u32;
        (0..1 << 20).take_while(|_| !VMA_REGISTRY.is_held_by_cpu(cpu)).find_map(|_| {
            let guard = VMA_REGISTRY.try_lock();
            if guard.is_none() {
                crate::arch::x86::smp::poll_tlb_shootdown();
                core::hint::spin_loop();
            }
            guard
        })?
    };
    let page = addr & !4095;
    let proc = reg.iter().find(|p| p.pd == pd)?;
    // Only memory that MADV_DONTNEED accepts, and never in place of contents
    // that are in the swap file.
    if !proc.swap.blank(page) {
        return None;
    }
    live_mmap(&mut reg, pd, addr, f)
}

#[cfg(target_arch = "x86_64")]
fn live_mmap<T>(
    reg: &mut Vec<ProcessVmas>,
    pd: PhysAddr,
    addr: u64,
    f: impl FnOnce(Option<u8>, Option<PhysAddr>) -> Option<T>,
) -> Option<T> {
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    if proc.is_leaving(addr, addr + 1) {
        return None;
    }
    let index = proc.reservations.partition_point(|r| r.end <= addr);
    if let Some(r) = proc.reservations.get(index) {
        if r.base <= addr {
            if !proc.vmas.contains(addr) { return None; }
            let (protection, shared) = r.fault(addr)?;
            let mapped = f(Some(protection), shared);
            if mapped.is_some() { proc.usage.fault(); }
            return mapped;
        }
    }
    // The page of a file must never become a blank one.
    if !proc.vmas.contains(addr) || proc.lazy.contains(addr) {
        return None;
    }
    // Linux reservations can span several mprotect regions. Read the
    // current access mask under the same lock as the liveness check.
    let regions = &proc.maps.regions;
    let i = regions.partition_point(|m| m.end <= addr);
    f(regions.get(i).filter(|m| m.start <= addr).map(|m| m.prot), None)
}

/// The same for the 2 MiB from `base`: private anonymous memory that the
/// program may write everywhere, without any page that is swapped out.
#[cfg(target_arch = "x86_64")]
pub(super) fn with_block<T>(pd: PhysAddr, base: u64, f: impl FnOnce(u8) -> Option<T>) -> Option<T> {
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    writable(proc, base, base + crate::memory::virtual_mem::blocks::SIZE, f)
}

/// The same for all of a small reservation around `addr`. The callback gets
/// its first and last address besides.
#[cfg(target_arch = "x86_64")]
pub(super) fn with_small<T>(pd: PhysAddr, addr: u64, f: impl FnOnce(u64, u64, u8) -> Option<T>) -> Option<T> {
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let region = proc.reservations.get(proc.reservations.partition_point(|r| r.end <= addr))?;
    let (base, end) = (region.base, region.end);
    if addr < base || end - base > SMALL {
        return None;
    }
    writable(proc, base, end, |protection| f(base, end, protection))
}

/// The smallest reservation of Windows. Programs that take one use all of it
/// as a rule.
#[cfg(target_arch = "x86_64")]
const SMALL: u64 = 1 << 16;

#[cfg(target_arch = "x86_64")]
fn writable<T>(proc: &mut ProcessVmas, base: u64, end: u64, f: impl FnOnce(u8) -> Option<T>) -> Option<T> {
    if !proc.vmas.next(base).is_some_and(|(lo, hi)| lo <= base && end <= hi)
        || proc.is_leaving(base, end)
        || proc.lazy.overlaps(base, end)
        || devices::overlaps(&proc.devices, base, end)
        || proc.swap.holds(base, end)
    {
        return None;
    }
    let reserved = proc.reservations.get(proc.reservations.partition_point(|r| r.end <= base))
        .filter(|r| r.base < end);
    let protection = if let Some(region) = reserved {
        region.whole(base, end)?
    } else {
        let regions = &proc.maps.regions;
        match regions.get(regions.partition_point(|m| m.end <= base)).filter(|m| m.start < end) {
            Some(m) if m.start <= base && end <= m.end && !m.shared && m.name.is_none() => m.prot,
            Some(_) => return None,
            None => 7,
        }
    };
    if protection & 2 == 0 {
        return None;
    }
    let counted = reserved.is_some();
    let mapped = f(protection);
    if counted && mapped.is_some() {
        proc.usage.fault();
    }
    mapped
}

/// Return true if `addr` lies inside a live mmap VMA for `pd`.
pub fn contains_addr(pd: PhysAddr, addr: u64) -> bool {
    let reg = VMA_REGISTRY.lock();
    let proc = match reg.iter().find(|p| p.pd == pd) {
        Some(proc) => proc,
        None => return false,
    };

    proc.vmas.contains(addr)
}

/// End of the unallocated interval at this address. Account for lazy VMAs
/// even when no page-table entries have been installed yet.
#[cfg(target_arch = "x86_64")]
pub(crate) fn gap_end(pd: PhysAddr, page: u64, limit: u64) -> Option<u64> {
    let reg = VMA_REGISTRY.lock();
    let ranges = &reg.iter().find(|p| p.pd == pd)?.vmas;
    let next = ranges.next(page).map_or(limit, |(base, _)| limit.min(base));
    (next > page).then_some(next)
}
