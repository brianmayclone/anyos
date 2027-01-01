//! Anonymous and shared reservations with separate commit and release lifetimes.
//! Keep allocation boundaries even when the main VMA map merges neighbors.
use super::{
    PhysAddr, Ranges, Spinlock, MMAP64_BASE, MMAP64_LIMIT, VMA_REGISTRY,
};
use alloc::{sync::Arc, vec::Vec};

mod placeholder;
pub(crate) use placeholder::{
    free_placeholder, map_placeholder, preserve_shared, replace_placeholder, reserve_placeholder,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placeholder {
    Ordinary,
    Vacant,
    Replaced,
}

/// Private reservation charge follows commitment, independently of residency.
/// The scheduler supplies the working set estimate only when sampled.
#[derive(Default)]
pub(super) struct Usage {
    private: u64,
    /// Most private bytes a job allows
    limit: Option<u64>,
    peak: u64,
    sampled_resident_peak: u64,
    faults: u32,
}

impl Usage {
    pub(super) fn fork(&self) -> Self {
        Self { private: self.private, limit: self.limit, peak: self.private, ..Self::default() }
    }

    pub(super) fn fault(&mut self) {
        self.faults = self.faults.wrapping_add(1);
    }

    pub(super) fn forget(&mut self, r: &Region) {
        if r.shared.is_none() {
            self.private -= overlap(&r.committed, r.base, r.end);
        }
    }

    fn allows(&self, bytes: u64) -> bool {
        self.limit.is_none_or(|limit| self.private.checked_add(bytes).is_some_and(|sum| sum <= limit))
    }

    fn charge(&mut self, bytes: u64) {
        self.private += bytes;
        self.peak = self.peak.max(self.private);
    }
}

pub(crate) fn usage(pd: PhysAddr, resident: u64) -> Option<(u32, u64, u64, u64)> {
    let mut reg = VMA_REGISTRY.lock();
    let usage = &mut reg.iter_mut().find(|p| p.pd == pd)?.usage;
    usage.sampled_resident_peak = usage.sampled_resident_peak.max(resident);
    Some((usage.faults, usage.sampled_resident_peak, usage.private, usage.peak))
}

/// Limit the committed private memory. A limit can only get tighter, and it
/// does not take back what is already in use.
pub(crate) fn limit(pd: PhysAddr, bytes: u64) -> bool {
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
    proc.usage.limit = Some(proc.usage.limit.map_or(bytes, |old| old.min(bytes)));
    true
}

/// A child process gets the limit of its parent.
pub(crate) fn inherit_limit(parent: PhysAddr, child: PhysAddr) {
    let mut reg = VMA_REGISTRY.lock();
    let limit = reg.iter().find(|p| p.pd == parent).and_then(|p| p.usage.limit);
    if let Some(proc) = reg.iter_mut().find(|p| p.pd == child) {
        proc.usage.limit = limit;
    }
}

/// Would the limit of a job refuse to commit this range?
pub(crate) fn over_limit(pd: PhysAddr, start: u64, end: u64) -> bool {
    let reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter().find(|p| p.pd == pd) else { return false };
    let used = proc.reservations.iter().find(|r| r.base <= start && end <= r.end)
        .map_or(0, |r| overlap(&r.committed, start, end));
    !proc.usage.allows(end - start - used)
}

// Intersect only the affected runs. Repeated commits do not charge twice.
fn overlap(ranges: &Ranges, start: u64, end: u64) -> u64 {
    let first = ranges.0.partition_point(|&(_, hi)| hi <= start);
    ranges.0[first..].iter().take_while(|&&(lo, _)| lo < end)
        .map(|&(lo, hi)| hi.min(end) - lo.max(start)).sum()
}

// An uncommitted page must fault even when another view has adjacent pages
// committed. A committed page obtains its shared frame on the first fault.
enum Page {
    Reserved,
    Committed,
    Resident(PhysAddr),
}
#[cfg(target_arch = "x86_64")]
impl Drop for Page {
    fn drop(&mut self) {
        if let Page::Resident(frame) = self {
            crate::memory::virtual_mem::release_shared_frame(*frame);
        }
    }
}

/// Pages of a section. Entries exist in pieces from the first use, a large
/// section costs little until then.
struct Pages {
    pieces: Vec<Vec<Page>>, // empty: every page is as at the start
    count: usize,
    committed: bool,
    #[cfg(feature = "kunit")]
    fail_next_piece: bool,
}

const PIECE: usize = 512;

impl Pages {
    fn reserved(&self, index: usize) -> bool {
        match self.pieces[index / PIECE].get(index % PIECE) {
            Some(page) => matches!(page, Page::Reserved),
            None => !self.committed,
        }
    }

    /// End of the pages from `index` on that are alike, at most `limit`.
    fn alike(&self, index: usize, limit: usize) -> usize {
        let reserved = self.reserved(index);
        let mut at = index;
        while at < limit && self.reserved(at) == reserved {
            // An untouched piece needs only one look.
            let untouched = self.pieces[at / PIECE].is_empty();
            at = if untouched { (at / PIECE + 1) * PIECE } else { at + 1 };
        }
        at.min(limit)
    }

    fn entry(&mut self, index: usize) -> Option<&mut Page> {
        if index >= self.count {
            return None;
        }
        let piece = &mut self.pieces[index / PIECE];
        if piece.is_empty() {
            #[cfg(feature = "kunit")]
            if core::mem::take(&mut self.fail_next_piece) {
                return None;
            }
            // A small fixed view should pay only for its actual frame entries.
            let length = PIECE.min(self.count - (index / PIECE) * PIECE);
            piece.try_reserve_exact(length).ok()?;
            let committed = self.committed;
            piece.resize_with(length, || if committed { Page::Committed } else { Page::Reserved });
        }
        piece.get_mut(index % PIECE)
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_piece_lengths(count: usize) -> Option<(usize, usize)> {
    let section = SharedPages::new(count as u64 * 4096)?;
    let mut pages = section.pages.lock();
    pages.entry(count.checked_sub(1)?)?;
    pages.entry(0)?;
    if pages.entry(count).is_some() {
        return None;
    }
    Some((pages.pieces.first()?.len(), pages.pieces.last()?.len()))
}

pub(crate) struct SharedPages {
    pages: Spinlock<Pages>,
    // Views outlive the handle of the section, and so does its room.
    _room: Option<crate::fs::vfs::shm::Room>,
}

impl SharedPages {
    #[cfg(feature = "kunit")]
    pub(super) fn fail_next_piece(&self) {
        self.pages.lock().fail_next_piece = true;
    }

    pub(crate) fn new(size: u64) -> Option<Arc<Self>> {
        Self::filled(size, None)
    }

    /// Every page may be used at once and gets its frame on the first access.
    pub(crate) fn committed(size: u64) -> Option<Arc<Self>> {
        Self::filled(size, Some(crate::fs::vfs::shm::Room::new(size)?))
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn frame(&self, index: usize, mut free: impl FnMut() -> usize) -> Option<PhysAddr> {
        use crate::memory::{pager, physical, virtual_mem};
        let mut pages = self.pages.lock();
        let large = pages.committed;
        let state = pages.entry(index)?;
        match state {
            Page::Reserved => None,
            Page::Resident(frame) => Some(*frame),
            Page::Committed => {
                // Private allocations can consume the room left when the section
                // was created. Shared frames cannot be swapped out again.
                if large && free() <= pager::reserve_frames() {
                    return None;
                }
                let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
                // Other frame users need not hold the VMA registry lock.
                // Return our frame if a concurrent allocation crossed the limit.
                if (large && free() < pager::reserve_frames()) || !virtual_mem::zero_frame(frame) {
                    physical::free_frame(frame);
                    return None;
                }
                *state = Page::Resident(frame);
                Some(frame)
            }
        }
    }

    fn filled(size: u64, room: Option<crate::fs::vfs::shm::Room>) -> Option<Arc<Self>> {
        let count = usize::try_from(size.div_ceil(4096)).ok()?;
        let mut pieces = Vec::new();
        pieces.try_reserve_exact(count.div_ceil(PIECE)).ok()?;
        pieces.resize_with(count.div_ceil(PIECE), Vec::new);
        let pages = Spinlock::new(Pages {
            pieces, count, committed: room.is_some(),
            #[cfg(feature = "kunit")]
            fail_next_piece: false,
        });
        Some(Arc::new(Self { pages, _room: room }))
    }
}

#[derive(Clone)]
pub(super) struct SharedView {
    pages: Arc<SharedPages>,
    offset: usize,
}

#[derive(Clone)]
pub(super) struct Region {
    pub(super) base: u64,
    pub(super) end: u64,
    pub(super) committed: Ranges,
    pub(super) releasing: bool,
    discarding: Vec<(u64, u64)>,
    pub(super) initial: u32,
    shared: Option<SharedView>,
    placeholder: Placeholder,
    // Sorted protection changes within private regions. Never allocate one
    // entry per page of a large, sparsely committed address reservation.
    changes: Vec<(u64, u32)>,
}

fn access(protection: u32) -> u8 {
    match protection {
        2 => 1,
        4 => 3,
        0x10 | 0x20 => 5, // x86 cannot execute without reading
        0x40 => 7,
        _ => 0,
    }
}

#[cfg(target_arch = "x86_64")]
fn protect_pages(pd: PhysAddr, start: u64, end: u64, prot: u64) -> bool {
    use crate::memory::virtual_mem::{foreign, protect_user_pages};
    if foreign::is_foreign(pd) {
        foreign::protect(pd, start, end, prot)
    } else {
        protect_user_pages(start, end, prot)
    }
}

/// Unmap a range that is closed for faults.
fn discard_pages(pd: PhysAddr, start: u64, end: u64) {
    #[cfg(target_arch = "x86_64")]
    if crate::memory::virtual_mem::foreign::is_foreign(pd) {
        let freed = super::with_space(pd, || crate::memory::virtual_mem::foreign::discard(pd, start, end));
        crate::task::scheduler::adjust_space_user_pages(pd, -freed.unwrap_or(0));
        return;
    }
    let freed = crate::syscall::handlers::discard_process_pages(start, end);
    crate::task::scheduler::adjust_current_user_pages(-freed);
}

impl Region {
    /// The pages of a section, for a caller that lets go of them later.
    pub(super) fn take_view(&mut self) -> Option<SharedView> {
        self.shared.take()
    }

    fn protection(&self, addr: u64) -> (u32, u64) {
        let i = self.changes.partition_point(|&(base, _)| base <= addr);
        let current = if i == 0 { self.initial } else { self.changes[i - 1].1 };
        (current, self.changes.get(i).map_or(self.end, |entry| entry.0))
    }

    fn set_protection(&mut self, pd: PhysAddr, start: u64, end: u64, value: u32) -> bool {
        let (old, limit) = self.protection(start);
        if old == value && limit >= end {
            return true;
        }
        if self.changes.try_reserve(2).is_err() {
            return false;
        }
        // Keep the registry lock across the PTE update so demand faults
        // cannot install a page with stale permissions in the meantime.
        #[cfg(target_arch = "x86_64")]
        if self.committed.next(start).is_some_and(|(lo, _)| lo < end)
            && !protect_pages(pd, start, end, access(value) as u64)
        {
            return false;
        }
        let after = self.protection(end).0;
        let i = self.changes.partition_point(|&(base, _)| base < start);
        let j = self.changes.partition_point(|&(base, _)| base <= end);
        self.changes.drain(i..j);
        if end < self.end && after != value {
            self.changes.insert(i, (end, after));
        }
        let before = if i == 0 { self.initial } else { self.changes[i - 1].1 };
        if before != value {
            self.changes.insert(i, (start, value));
        }
        true
    }

    /// Access to a range that is private, committed and protected alike.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn whole(&self, start: u64, end: u64) -> Option<u8> {
        let (protection, limit) = self.protection(start);
        (!self.releasing && self.shared.is_none() && self.base <= start && limit >= end
            && self.discarding.iter().all(|&(lo, hi)| hi <= start || end <= lo)
            && self.committed.next(start).is_some_and(|(lo, hi)| lo <= start && end <= hi))
            .then_some(access(protection))
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn fault(&self, addr: u64) -> Option<(u8, Option<PhysAddr>)> {
        if self.releasing {
            return None;
        }
        let Some(view) = &self.shared else {
            return self
                .committed
                .contains(addr)
                .then_some((access(self.protection(addr).0), None));
        };
        let index = view.offset + ((addr - self.base) / 4096) as usize;
        let frame = view.pages.frame(index, crate::memory::physical::free_frame_count)?;
        Some((if self.initial == 4 { 3 } else { 1 }, Some(frame)))
    }
}

pub(crate) fn map_shared(
    pd: PhysAddr,
    preferred: Option<u64>,
    size: u64,
    pages: Arc<SharedPages>,
    offset: u64,
    writable: bool,
    narrow: bool,
) -> Option<u64> {
    let offset = usize::try_from(offset / 4096).ok()?;
    if offset.checked_add((size / 4096) as usize)? > pages.pages.lock().count {
        return None;
    }
    reserve_region(
        pd,
        preferred,
        size,
        if writable { 4 } else { 2 },
        false,
        Some(SharedView { pages, offset }),
        Placeholder::Ordinary,
        narrow,
        false,
    )
}

pub(crate) fn reserve(
    pd: PhysAddr,
    preferred: Option<u64>,
    size: u64,
    initial: u32,
    commit: bool,
    narrow: bool,
    top_down: bool,
) -> Option<u64> {
    reserve_region(pd, preferred, size, initial, commit, None, Placeholder::Ordinary, narrow, top_down)
}

/// End of the addresses a 64-bit program can ask for by name.
const NAMED_LIMIT: u64 = 0x0000_7FFE_0000_0000;

fn reserve_region(
    pd: PhysAddr,
    preferred: Option<u64>,
    size: u64,
    initial: u32,
    commit: bool,
    shared: Option<SharedView>,
    placeholder: Placeholder,
    narrow: bool,
    top_down: bool,
) -> Option<u64> {
    if size == 0 || size & 4095 != 0 {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    if let Some(base) = preferred {
        super::released::settle(pd, base, base.checked_add(size)?);
    }
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    if commit && shared.is_none() && !proc.usage.allows(size) {
        return None;
    }
    let base = if let Some(base) = preferred {
        let end = base.checked_add(size)?;
        // A 64-bit program may name any address of the user half. Script
        // engines pick random ones for ranges of many gigabytes. The end
        // holds the process block and the stack.
        let (low, high) = if narrow {
            proc.low
        } else {
            (MMAP64_BASE, NAMED_LIMIT)
        };
        if base < low || base & 0xffff != 0 || end > high {
            return None;
        }
        // Never replace an existing mapping. The VMA insertion below
        // also rejects a reservation with no physical pages yet.
        #[cfg(target_arch = "x86_64")]
        {
            use crate::memory::virtual_mem::{first_occupied_user_page, foreign};
            let occupied = if foreign::is_foreign(pd) {
                foreign::first_occupied(pd, base, end)
            } else {
                first_occupied_user_page(base, end)
            };
            if occupied != end {
                return None;
            }
        }
        base
    } else if top_down {
        let (low, mut high) = if narrow { proc.low } else { (MMAP64_BASE, MMAP64_LIMIT) };
        loop {
            let start = proc.vmas.gap_down(low, size, high, 0x10000)?;
            // Pages outside the VMA list, such as loader mappings, end the
            // candidate. Each round searches strictly below the page found.
            #[cfg(target_arch = "x86_64")]
            {
                use crate::memory::virtual_mem::{first_occupied_user_page, foreign};
                let occupied = if foreign::is_foreign(pd) {
                    foreign::first_occupied(pd, start, start + size)
                } else {
                    first_occupied_user_page(start, start + size)
                };
                if occupied != start + size {
                    high = occupied;
                    continue;
                }
            }
            break start;
        }
    } else {
        let padded = size.checked_add(0xf000)?;
        let (low, hint, high) = if narrow {
            (proc.low.0, proc.mmap_hint, proc.low.1)
        } else {
            (MMAP64_BASE, proc.mmap64_hint, MMAP64_LIMIT)
        };
        let start = proc
            .vmas
            .gap(hint, padded, high)
            .or_else(|| proc.vmas.gap(low, padded, high))?;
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
    if commit && shared.is_none() {
        proc.usage.charge(size);
    }
    proc.reservations.insert(
        i,
        Region {
            base,
            end,
            committed,
            releasing: false,
            discarding: Vec::new(),
            initial,
            shared,
            placeholder,
            changes: Vec::new(),
        },
    );
    if top_down && preferred.is_none() {
        // The search from below continues where it was.
    } else if narrow {
        proc.mmap_hint = end;
    } else if preferred.is_none() {
        proc.mmap64_hint = end;
    }
    Some(base)
}

pub(crate) fn commit(pd: PhysAddr, start: u64, end: u64, protection: u32) -> bool {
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
    if r.placeholder == Placeholder::Vacant || r.releasing
        || r.discarding.iter().any(|&(lo, hi)| lo < end && start < hi)
    {
        return false;
    }
    if let Some(view) = &r.shared {
        if r.initial != 4 || protection != 4 {
            return false;
        }
        let first = view.offset + ((start - r.base) / 4096) as usize;
        let limit = view.offset + ((end - r.base) / 4096) as usize;
        let mut pages = view.pages.pages.lock();
        if pages.committed {
            return true;
        }
        // Prepare every piece before making any change visible in any view.
        // On failure the new entries still describe the original reserved pages.
        for piece in first / PIECE..=(limit - 1) / PIECE {
            if pages.entry(piece * PIECE).is_none() {
                return false;
            }
        }
        for index in first..limit {
            let page = &mut pages.pieces[index / PIECE][index % PIECE];
            if matches!(page, Page::Reserved) {
                *page = Page::Committed;
            }
        }
        return true;
    }
    // The protection of the reservation does not limit its commits, and a
    // repeated commit changes the protection of resident pages. Script
    // engines switch their code pages this way.
    let repeated = overlap(&r.committed, start, end);
    if !proc.usage.allows(end - start - repeated) {
        return false;
    }
    if r.committed.0.try_reserve(2).is_err() || !r.set_protection(pd, start, end, protection) {
        return false;
    }
    // A repeat or overlapping commit preserves already resident frames.
    r.committed.remove(start, end);
    if !r.committed.insert(start, end) {
        return false;
    }
    proc.usage.charge(end - start - repeated);
    true
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn protect(pd: PhysAddr, start: u64, end: u64, protection: u32) -> Option<u32> {
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let r = proc.reservations.iter_mut().find(|r| r.base <= start && end <= r.end)?;
    if r.releasing || start >= end
        || r.discarding.iter().any(|&(lo, hi)| lo < end && start < hi)
        || !matches!(protection, 1 | 2 | 4 | 0x10 | 0x20 | 0x40)
    {
        return None;
    }
    if let Some(view) = &r.shared {
        // Section rights are fixed. An idempotent request still needs every
        // page committed, including pages beyond a committed prefix.
        if protection != r.initial {
            return None;
        }
        let first = view.offset + ((start - r.base) / 4096) as usize;
        let limit = view.offset + ((end - r.base) / 4096) as usize;
        let pages = view.pages.pages.lock();
        return (!pages.reserved(first) && pages.alike(first, limit) == limit).then_some(r.initial);
    }
    let (lo, hi) = r.committed.next(start)?;
    if lo > start || hi < end {
        return None;
    }
    let old = r.protection(start).0;
    r.set_protection(pd, start, end, protection).then_some(old)
}

pub(crate) fn query(pd: PhysAddr, page: u64) -> Option<(u64, u64, u32, u32, bool)> {
    let reg = VMA_REGISTRY.lock();
    let proc = reg.iter().find(|p| p.pd == pd)?;
    let r = proc
        .reservations
        .iter()
        .find(|r| r.base <= page && page < r.end && !r.releasing)?;
    if let Some(view) = &r.shared {
        let first = view.offset + ((page - r.base) / 4096) as usize;
        let limit = view.offset + ((r.end - r.base) / 4096) as usize;
        let pages = view.pages.pages.lock();
        let reserved = pages.reserved(first);
        let count = pages.alike(first, limit) - first;
        return Some((
            r.base,
            page + count as u64 * 4096,
            r.initial,
            if reserved { 0 } else { r.initial },
            true,
        ));
    }
    let (end, committed) = match r.committed.next(page) {
        Some((lo, hi)) if lo <= page => (hi, true),
        Some((lo, _)) => (lo, false),
        None => (r.end, false),
    };
    let (protection, limit) = if committed { r.protection(page) } else { (0, end) };
    Some((r.base, end.min(limit), r.initial, protection, false))
}

/// Discard complete pages but keep the private address reservation. For a
/// zero length Windows requires the original base and discards all pages.
pub(crate) fn decommit(pd: PhysAddr, base: u64, size: u64) -> Option<(u64, u64)> {
    discard(pd, base, size, false)
}

/// MEM_RESET releases resident frames without changing commit or protection.
/// A later fault repopulates each page from the private zero-fill path. Pages
/// that are only reserved hold nothing and are passed over: Chromium resets
/// whole sparse cages of several GiB and stops if that fails.
pub(crate) fn reset(pd: PhysAddr, base: u64, size: u64) -> Option<(u64, u64)> {
    if size == 0 { return None; }
    discard(pd, base, size, true)
}

/// The next committed pages from `at` on, up to `end`.
fn committed_run(pd: PhysAddr, start: u64, at: u64, end: u64) -> Option<(u64, u64)> {
    let reg = VMA_REGISTRY.lock();
    let r = reg.iter().find(|p| p.pd == pd)?.reservations.iter().find(|r| r.base <= start && start < r.end)?;
    let (lo, hi) = r.committed.next(at)?;
    (at < end && lo < end).then_some((lo.max(at), hi.min(end)))
}

fn discard(pd: PhysAddr, base: u64, size: u64, reset: bool) -> Option<(u64, u64)> {
    let start = base & !4095;
    let end = {
        let mut reg = VMA_REGISTRY.lock();
        let proc = reg.iter_mut().find(|p| p.pd == pd)?;
        let r = proc.reservations.iter_mut().find(|r| r.base <= start && start < r.end)?;
        if r.placeholder == Placeholder::Vacant || r.releasing || r.shared.is_some()
            || (size == 0 && base != r.base)
        {
            return None;
        }
        let end = if size == 0 { r.end } else { base.checked_add(size)?.checked_add(4095)? & !4095 };
        if end > r.end || r.discarding.iter().any(|&(lo, hi)| lo < end && start < hi) {
            return None;
        }
        if !reset && !r.committed.next(start).is_some_and(|(lo, _)| lo < end) {
            return Some((start, end - start));
        }
        // Exclude overlapping range changes until shootdown completes.
        // Only decommit removes the right to fault pages back in.
        r.discarding.try_reserve(1).ok()?;
        if !reset {
            r.committed.0.try_reserve(1).ok()?;
            proc.usage.private -= overlap(&r.committed, start, end);
            r.committed.remove(start, end);
        }
        r.discarding.push((start, end));
        end
    };
    if reset {
        // Only what is committed, the rest can be very large.
        let mut at = start;
        while let Some((lo, hi)) = committed_run(pd, start, at, end) {
            discard_pages(pd, lo, hi);
            at = hi;
        }
    } else {
        discard_pages(pd, start, end);
    }
    let mut reg = VMA_REGISTRY.lock();
    let proc = reg.iter_mut().find(|p| p.pd == pd)?;
    let r = proc.reservations.iter_mut().find(|r| r.base <= start && start < r.end)?;
    r.discarding.retain(|&span| span != (start, end));
    Some((start, end - start))
}

pub(crate) fn release(pd: PhysAddr, base: u64) -> bool {
    release_inner(pd, base, false, None)
}

pub(crate) fn unmap_shared(pd: PhysAddr, base: u64) -> bool {
    release_inner(pd, base, true, None)
}

fn release_inner(pd: PhysAddr, base: u64, shared: bool, preserve: Option<u64>) -> bool {
    let (end, ranges) = {
        let mut reg = VMA_REGISTRY.lock();
        let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else {
            return false;
        };
        let i = proc.reservations.partition_point(|r| r.end <= base);
        let Some(r) = proc.reservations.get_mut(i) else { return false };
        if r.releasing || !r.discarding.is_empty() || r.shared.is_some() != shared {
            return false;
        }
        if let Some(size) = preserve {
            if r.placeholder == Placeholder::Vacant {
                return placeholder::split(&mut proc.reservations, i, base, size);
            }
            if r.placeholder != Placeholder::Replaced || (size != 0 && size != r.end - r.base) {
                return false;
            }
        }
        if r.base != base { return false; }
        r.releasing = true;
        proc.usage.forget(r);
        (r.end, core::mem::take(&mut r.committed))
    };
    // Faults and recommits are blocked until the last frame is unmapped.
    // Avoid walking the uncommitted part of large sparse reservations.
    if shared {
        discard_pages(pd, base, end);
    }
    #[cfg(target_arch = "x86_64")]
    if preserve.is_none() && !shared && !crate::memory::virtual_mem::foreign::is_foreign(pd)
        && super::released::small(end - base, ranges.0.iter().map(|range| range.1 - range.0).sum())
        && super::released::postpone(pd, base, end, &ranges.0)
    {
        return true;
    }
    for (lo, hi) in ranges.0 {
        discard_pages(pd, lo, hi);
    }
    if preserve.is_some() { return placeholder::restore(pd, base, end); }
    super::free_region64(pd, base, end - base);
    true
}
