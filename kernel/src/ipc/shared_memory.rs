//! Shared memory regions for zero-copy IPC between processes.
//!
//! A shared region is a set of physical frames that can be mapped into multiple
//! process address spaces. Reference counting ensures frames are freed only when
//! all mappings are released and the owner has destroyed the region.
//!
//! Virtual address allocation for SHM mappings starts at [`SHM_BASE`] (0x10000000)
//! and bumps upward per-process, well above DLLs (0x04000000) and program code
//! (0x08000000).

use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::physical;
use crate::memory::virtual_mem;
use crate::memory::FRAME_SIZE;
use crate::sync::spinlock::Spinlock;
use alloc::sync::Arc;
use alloc::vec::Vec;

#[cfg(target_arch = "x86_64")]
pub(crate) mod guess;
pub(crate) mod sysv;

/// Base virtual address for SHM mappings in user processes.
const SHM_BASE: u64 = 0x1000_0000;

/// Tracks where an SHM region is mapped in a specific process.
struct ShmMapping {
    pd: PhysAddr,
    vaddr: u64,
    retiring: bool,
}

/// A reference-counted shared memory region backed by physical frames.
pub struct SharedRegion {
    /// Unique region identifier (>0).
    pub id: u32,
    /// Backing physical frames in page order.
    physical_frames: Arc<RegionPages>,
    /// Total size in bytes (page-aligned).
    pub size: usize,
    /// TID of the creating process (0 = owner released / destroyed).
    pub owner_tid: u32,
    close_offset: Option<usize>,
    owner_pd: Option<PhysAddr>,
    #[cfg(target_arch = "x86_64")]
    sysv: Option<sysv::Segment>,
    /// Active per-process mappings.
    mappings: Vec<ShmMapping>,
}

static SHARED_REGIONS: Spinlock<Vec<SharedRegion>> = Spinlock::new(Vec::new());
/// For System V segments, which have owners and rights of their own.
static NEXT_REGION_ID: Spinlock<u32> = Spinlock::new(1);

const FIRST_NUMBER: u32 = 0x100_0000;
/// Windows programs use the number as the handle of a window. Handles from here
/// on are controls and helper windows, see `create_window` in `windows/ui.rs`.
pub(crate) const END_OF_NUMBERS: u32 = 0x4000_0000;

/// Who knows the number of a region may map it, so nobody can work it out from
/// another one. The low numbers belong to System V.
struct Numbers([u32; 4]);

impl Numbers {
    /// Take them before the lock, the random source can be slow.
    fn draw() -> Self {
        let mut bytes = [0u8; 16];
        crate::random::fill_random(&mut bytes);
        Self(core::array::from_fn(|i| {
            u32::from_ne_bytes(core::array::from_fn(|j| bytes[i * 4 + j])) % (END_OF_NUMBERS - FIRST_NUMBER) + FIRST_NUMBER
        }))
    }

    fn free(&self, regions: &[SharedRegion]) -> Option<u32> {
        self.0.into_iter().find(|id| regions.iter().all(|r| r.id != *id))
    }
}

/// Maximum total SHM bytes for normal apps (256 MiB).
const MAX_SHM_NORMAL: usize = 256 * 1024 * 1024;

/// Maximum total SHM bytes for system services (compositor, etc.) (1 GiB).
/// The compositor manages window surfaces for ALL apps — at 4K resolution
/// a single surface is ~33 MiB (3840*2160*4), so this must be generous.
const MAX_SHM_SYSTEM: usize = 1024 * 1024 * 1024;

/// Maximum number of SHM regions a single process may own.
const MAX_SHM_REGIONS_PER_PROCESS: usize = 1024;

/// Allocate and zero frames through the kernel's physical mapping before
/// publishing a region. A large surface must not hold SHARED_REGIONS during
/// clearing, or expose prior contents through a partially installed mapping.
fn allocate_zeroed(pages: usize) -> Option<Vec<PhysAddr>> {
    let mut frames = Vec::new();
    frames.try_reserve_exact(pages).ok()?;
    for _ in 0..pages {
        if let Some(frame) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) {
            frames.push(frame);
            if virtual_mem::zero_frame(frame) {
                continue;
            }
        }
        for frame in frames {
            physical::free_frame(frame);
        }
        return None;
    }
    Some(frames)
}

/// Create a new shared memory region of the given size (rounded up to page size).
/// Returns the region ID (>0), or `None` on allocation failure or limit exceeded.
pub fn create(size: usize, owner_tid: u32) -> Option<u32> {
    create_region(size, owner_tid, None)
}

/// The kernel protocol selects an aligned AtomicU32, never a user pointer.
/// A surviving reader can then observe an abnormal writer exit as EOF.
pub(crate) fn create_with_close_flag(size: usize, owner_tid: u32, offset: usize) -> Option<u32> {
    if offset % 4 != 0 || offset.checked_add(4)? > size {
        return None;
    }
    create_region(size, owner_tid, Some(offset))
}

impl SharedRegion {
    fn signal_close(&mut self) {
        let Some(offset) = self.close_offset.take() else { return };
        let frame = self.physical_frames.0[offset / FRAME_SIZE];
        if let Some(page) = crate::memory::physmap::phys_to_virt(frame) {
            // SHARED_REGIONS keeps the backing frame alive through this store,
            // even if the reaper is using a different address space.
            let flag = unsafe {
                &*page.add(offset % FRAME_SIZE).cast::<core::sync::atomic::AtomicU32>()
            };
            flag.store(1, core::sync::atomic::Ordering::Release);
        }
    }
}

pub(crate) fn owner_exited(tid: u32) {
    for region in SHARED_REGIONS.lock().iter_mut() {
        if region.owner_tid == tid && region.close_offset.is_some() {
            region.signal_close();
        }
    }
}

fn create_region(size: usize, owner_tid: u32, close_offset: Option<usize>) -> Option<u32> {
    let pages = size.checked_add(FRAME_SIZE - 1)? / FRAME_SIZE;
    if pages == 0 {
        return None;
    }

    // Determine per-process SHM limit based on capabilities.
    // System services (compositor, system apps) get a higher limit since
    // the compositor manages window surfaces for all running applications.
    let is_system = crate::task::scheduler::thread_has_cap(
        owner_tid,
        crate::task::capabilities::CAP_COMPOSITOR | crate::task::capabilities::CAP_SYSTEM,
    );
    let max_bytes = if is_system {
        MAX_SHM_SYSTEM
    } else {
        MAX_SHM_NORMAL
    };

    let owner_pd = crate::task::scheduler::current_thread_page_directory()?;
    let fits = |regions: &[SharedRegion]| {
        let mut bytes = 0;
        let mut count = 0;
        for r in regions.iter().filter(|r| r.owner_pd == Some(owner_pd)) {
            bytes += r.size;
            count += 1;
        }
        count < MAX_SHM_REGIONS_PER_PROCESS && pages <= max_bytes.saturating_sub(bytes) / FRAME_SIZE
    };
    if !fits(&SHARED_REGIONS.lock()) {
        return None;
    }

    let frames = allocate_zeroed(pages)?;
    let numbers = Numbers::draw();

    let mut region = SharedRegion {
        id: 0,
        physical_frames: Arc::new(RegionPages(frames)),
        size: pages * FRAME_SIZE,
        owner_tid,
        close_offset,
        owner_pd: Some(owner_pd),
        #[cfg(target_arch = "x86_64")]
        sysv: None,
        mappings: Vec::new(),
    };

    // Another thread may have published a region during frame allocation.
    let mut regions = SHARED_REGIONS.lock();
    if !fits(&regions) {
        drop(regions);
        drop(region);
        return None;
    }
    let Some(id) = numbers.free(&regions) else {
        drop(regions);
        drop(region);
        return None;
    };
    region.id = id;
    regions.push(region);
    Some(id)
}

/// Create a kernel-owned shared memory region.
///
/// This is used for pseudo-devices that need to expose an anyOS SHM backing
/// store to user processes without tying the region lifetime to the first
/// opener. The region is freed when its last mapping is removed and the caller
/// drops its own global reference by replacing the region id.
pub fn create_kernel(size: usize) -> Option<u32> {
    let pages = size.checked_add(FRAME_SIZE - 1)? / FRAME_SIZE;
    if pages == 0 {
        return None;
    }

    let frames = allocate_zeroed(pages)?;
    let numbers = Numbers::draw();

    let pages_owner = Arc::new(RegionPages(frames));
    let mut regions = SHARED_REGIONS.lock();
    let id = numbers.free(&regions)?;
    regions.push(SharedRegion {
        id,
        physical_frames: pages_owner,
        size: pages * FRAME_SIZE,
        owner_tid: 0,
        close_offset: None,
        owner_pd: None,
        #[cfg(target_arch = "x86_64")]
        sysv: None,
        mappings: Vec::new(),
    });
    Some(id)
}

#[cfg(feature = "kunit")]
pub(crate) fn release_kernel(id: u32) {
    let mut regions = SHARED_REGIONS.lock();
    let gone = regions.iter().position(|r| r.id == id && r.mappings.is_empty()).map(|at| regions.swap_remove(at));
    drop(regions);
    drop(gone);
}

/// Map a shared memory region into the calling process's address space.
///
/// Uses recursive mapping on the current CR3 (which is the caller's PD during
/// a syscall). Returns the virtual address where the region was mapped, or 0
/// on failure. If the region is already mapped in this address space, returns the
/// existing mapping address.
pub fn map_into_current(region_id: u32) -> u64 {
    map_region(region_id, None, None)
}

/// A temporary IPC reader must never accidentally borrow and then unmap an
/// existing mapping (e.g. a window surface). Validate all three properties
/// under the same lock used to install the new mapping.
pub fn map_transfer(region_id: u32, owner_tid: u32, bytes: usize) -> u64 {
    if owner_tid == 0 || bytes == 0 {
        return 0;
    }
    let Some(end) = bytes.checked_add(FRAME_SIZE - 1) else {
        return 0;
    };
    map_region(
        region_id,
        Some((owner_tid, end / FRAME_SIZE * FRAME_SIZE)),
        None,
    )
}

fn map_region(region_id: u32, transfer: Option<(u32, usize)>, linux: Option<(u32, u32, bool)>) -> u64 {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return 0;
    };
    let mut regions = SHARED_REGIONS.lock();

    let idx = match regions.iter().position(|r| r.id == region_id) {
        Some(i) => i,
        None => return 0,
    };

    #[cfg(target_arch = "x86_64")]
    match (regions[idx].sysv.as_ref(), linux) {
        (None, None) => {}
        (Some(seg), Some((ns, uid, read_only))) if seg.can_map(ns, uid, read_only) => {}
        _ => return 0,
    }
    if transfer
        .is_some_and(|(owner, size)| regions[idx].owner_tid != owner || regions[idx].size != size)
    {
        return 0;
    }
    // Return existing mapping if already mapped in this address space
    if let Some(mapping) = regions[idx]
        .mappings
        .iter()
        .find(|m| m.pd == pd && linux.is_none())
    {
        return if transfer.is_some() || mapping.retiring {
            0
        } else {
            mapping.vaddr
        };
    }

    // Find a free virtual address for this mapping
    let Some(vaddr) = find_free_shm_addr(pd, &regions, regions[idx].size as u64) else {
        return 0;
    };
    let pages = regions[idx].physical_frames.0.len();
    #[cfg(target_arch = "x86_64")]
    let flags = (if matches!(linux, Some((_, _, true))) {
        0x05
    } else {
        0x07
    }) | virtual_mem::page_nx_flag()
        | virtual_mem::PTE_BORROWED
        | virtual_mem::PTE_SHARED;
    #[cfg(not(target_arch = "x86_64"))]
    let flags = 0x07;

    // Map each page into the current process's address space
    for i in 0..pages {
        let frame = regions[idx].physical_frames.0[i];
        let va = VirtAddr::new(vaddr + (i * FRAME_SIZE) as u64);
        if !virtual_mem::map_page(va, frame, flags) {
            for j in 0..i {
                virtual_mem::unmap_page(VirtAddr::new(vaddr + (j * FRAME_SIZE) as u64));
            }
            release_window(pd, vaddr, (pages * FRAME_SIZE) as u64);
            return 0;
        }
    }

    regions[idx].mappings.push(ShmMapping {
        pd,
        vaddr,
        retiring: false,
    });
    vaddr
}

pub fn unmap_from_current(region_id: u32) -> bool {
    unmap(region_id, None)
}

/// Linux munmap of a complete pseudo-device mapping.
pub fn unmap_from_current_by_addr(region_id: u32, addr: u64, len: u64) -> bool {
    let mask = FRAME_SIZE as u64 - 1;
    let Some(len) = len.checked_add(mask) else {
        return false;
    };
    unmap(region_id, Some((addr, len & !mask)))
}

fn unmap(region_id: u32, range: Option<(u64, u64)>) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return false;
    };
    let (vaddr, size) = {
        let mut regions = SHARED_REGIONS.lock();
        let Some(region) = regions.iter_mut().find(|r| r.id == region_id) else {
            return false;
        };
        let Some(mapping) = region
            .mappings
            .iter_mut()
            .find(|m| m.pd == pd && range.is_none_or(|(addr, _)| m.vaddr == addr))
        else {
            return false;
        };
        if mapping.retiring
            || range.is_some_and(|(addr, len)| addr != mapping.vaddr || len < region.size as u64)
        {
            return false;
        }
        // Keep both the range and its frames reserved until remote TLBs have
        // acknowledged the invalidation. Never wait for IPIs under this lock.
        mapping.retiring = true;
        for i in 0..region.physical_frames.0.len() {
            virtual_mem::unmap_page(VirtAddr::new(mapping.vaddr + (i * FRAME_SIZE) as u64));
        }
        (mapping.vaddr, (region.physical_frames.0.len() * FRAME_SIZE) as u64)
    };
    #[cfg(target_arch = "x86_64")]
    virtual_mem::flush_user_translations();
    release_window(pd, vaddr, size);
    let mut regions = SHARED_REGIONS.lock();
    if let Some(idx) = regions.iter().position(|r| r.id == region_id) {
        regions[idx].mappings.retain(|m| {
            m.pd != pd || !m.retiring || range.is_some_and(|(addr, _)| addr != m.vaddr)
        });
        if let Some(dead) = take_unused(&mut regions, idx) {
            drop(regions);
            drop(dead);
        }
    }
    true
}

/// Only the owning address space may release the region.
pub fn destroy(region_id: u32, _caller_tid: u32) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return false;
    };
    let mut regions = SHARED_REGIONS.lock();
    let Some(idx) = regions
        .iter()
        .position(|r| r.id == region_id && r.owner_pd == Some(pd))
    else {
        return false;
    };
    regions[idx].signal_close();
    regions[idx].owner_tid = 0;
    regions[idx].owner_pd = None;
    if let Some(dead) = take_unused(&mut regions, idx) {
        drop(regions);
        drop(dead);
    }
    true
}

/// Copy a few bytes out of a region that another process has mapped.
///
/// Reads through the kernel's physical mapping, so the caller needs no
/// mapping of its own. The writer may be active: only single aligned words
/// are consistent.
pub(crate) fn peek(region_id: u32, offset: usize, out: &mut [u8]) -> bool {
    let Some(end) = offset.checked_add(out.len()) else { return false };
    let regions = SHARED_REGIONS.lock();
    let Some(region) = regions.iter().find(|r| r.id == region_id && end <= r.size) else {
        return false;
    };
    for (i, byte) in out.iter_mut().enumerate() {
        let at = offset + i;
        let Some(frame) = region.physical_frames.0.get(at / FRAME_SIZE) else { return false };
        let Some(base) = crate::memory::physmap::phys_to_virt(*frame) else { return false };
        *byte = unsafe { base.add(at % FRAME_SIZE).read_volatile() };
    }
    true
}

/// Store one aligned word in a region that another process has mapped.
pub(crate) fn poke(region_id: u32, offset: usize, value: u32) -> bool {
    let regions = SHARED_REGIONS.lock();
    let Some(region) = regions.iter().find(|r| r.id == region_id) else { return false };
    if offset % 4 != 0 || offset.checked_add(4).map_or(true, |end| end > region.size) {
        return false;
    }
    let Some(frame) = region.physical_frames.0.get(offset / FRAME_SIZE) else { return false };
    let Some(base) = crate::memory::physmap::phys_to_virt(*frame) else { return false };
    let word = unsafe { &*(base.add(offset % FRAME_SIZE) as *const core::sync::atomic::AtomicU32) };
    word.store(value, core::sync::atomic::Ordering::Release);
    true
}

/// True if a region is mapped somewhere in `start..end` of the address space.
/// The program break must not grow over it, both would own the same pages.
pub(crate) fn is_mapped_within(pd: PhysAddr, start: u64, end: u64) -> bool {
    SHARED_REGIONS.lock().iter().any(|region| {
        region.mappings.iter().any(|mapping| {
            mapping.pd == pd && mapping.vaddr < end && start < mapping.vaddr + region.size as u64
        })
    })
}

/// The program break asks this before it grows. Neighbours are fine, any
/// shared page is not, and other address spaces do not matter.
#[cfg(feature = "kunit")]
pub(crate) fn test_break_overlap(ctx: &mut crate::kunit::TestContext) {
    let page = FRAME_SIZE as u64;
    let (pd, other) = (PhysAddr::new(page), PhysAddr::new(2 * page));
    let Some(id) = create_kernel(2 * FRAME_SIZE) else {
        ctx.expect_true(false, "region created");
        return;
    };
    if let Some(region) = SHARED_REGIONS.lock().iter_mut().find(|r| r.id == id) {
        region.mappings.push(ShmMapping { pd, vaddr: SHM_BASE, retiring: false });
    }
    let end = SHM_BASE + 2 * page;
    ctx.expect_false(is_mapped_within(pd, SHM_BASE - page, SHM_BASE), "break may end at the region");
    ctx.expect_true(is_mapped_within(pd, SHM_BASE - page, SHM_BASE + page), "break may not enter it");
    ctx.expect_true(is_mapped_within(pd, SHM_BASE - page, end + page), "break may not cover it");
    ctx.expect_true(is_mapped_within(pd, end - page, end), "break may not start inside");
    ctx.expect_false(is_mapped_within(pd, end, end + page), "break may start behind it");
    ctx.expect_false(is_mapped_within(other, SHM_BASE, end), "other programs are not affected");
    let mut regions = SHARED_REGIONS.lock();
    if let Some(at) = regions.iter().position(|r| r.id == id) {
        let dead = regions.swap_remove(at);
        drop(regions);
        drop(dead);
    }
}

/// Return the size of a shared memory region in bytes, or 0 if not found.
pub fn region_size(region_id: u32) -> usize {
    let regions = SHARED_REGIONS.lock();
    regions
        .iter()
        .find(|r| r.id == region_id)
        .map(|r| r.size)
        .unwrap_or(0)
}

/// The page-table walk has skipped these frames. Detach exactly once per
/// address space, before its root frame can be reused. A worker's exit must
/// never tear down mappings that are still in use by its siblings.
pub(crate) fn cleanup_address_space(pd: PhysAddr) {
    #[cfg(target_arch = "x86_64")]
    crate::syscall::linux::undo_semaphores(pd);
    let mut dead = Vec::new();
    let mut regions = SHARED_REGIONS.lock();
    for i in (0..regions.len()).rev() {
        let region = &mut regions[i];
        let count = region.mappings.len();
        region.mappings.retain(|m| m.pd != pd);
        if region.owner_pd == Some(pd) {
            region.signal_close();
            region.owner_pd = None;
            region.owner_tid = 0;
        } else if count == region.mappings.len() {
            continue;
        }
        if let Some(region) = take_unused(&mut regions, i) {
            dead.push(region);
        }
    }
    drop(regions);
    for region in dead {
        drop(region);
    }
}

/// The immutable backing list can be pinned across a fork without copying
/// or sorting all frames while SHARED_REGIONS is locked.
struct RegionPages(Vec<PhysAddr>);

impl Drop for RegionPages {
    fn drop(&mut self) {
        let mut batch = physical::FrameRelease::new();
        for &frame in &self.0 {
            batch.push(frame);
        }
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) struct ForkMappings {
    ranges: Vec<(u64, Arc<RegionPages>)>,
    range: usize,
    offset: usize,
}

#[cfg(target_arch = "x86_64")]
impl ForkMappings {
    /// Pin exactly the parent's mappings, without transferring ownership.
    /// The child is not runnable yet. Normal PD cleanup also rolls back
    /// any provisional mappings after a failed or incomplete fork.
    pub(crate) fn inherit(parent: PhysAddr, child: PhysAddr) -> Option<Self> {
        let mut ranges = Vec::new();
        let mut regions = SHARED_REGIONS.lock();
        for region in regions.iter_mut() {
            for index in 0..region.mappings.len() {
                let mapping = &region.mappings[index];
                if mapping.pd != parent {
                    continue;
                }
                if mapping.retiring {
                    return None;
                }
                let vaddr = mapping.vaddr;
                region.mappings.try_reserve(1).ok()?;
                ranges.try_reserve(1).ok()?;
                region.mappings.push(ShmMapping {
                    pd: child,
                    vaddr,
                    retiring: false,
                });
                ranges.push((vaddr, region.physical_frames.clone()));
            }
        }
        drop(regions);
        ranges.sort_unstable_by_key(|r| r.0);
        Some(Self { ranges, range: 0, offset: 0 })
    }

    /// The fork walker visits present PTEs in ascending VA order. Reject
    /// a concurrent unmap/remap rather than publishing an unpinned frame.
    pub(crate) fn visit(&mut self, vaddr: u64, frame: PhysAddr) -> bool {
        let Some((base, pages)) = self.ranges.get(self.range) else {
            return false;
        };
        if *base + (self.offset * FRAME_SIZE) as u64 != vaddr || pages.0[self.offset] != frame {
            return false;
        }
        self.offset += 1;
        if self.offset == pages.0.len() {
            self.range += 1;
            self.offset = 0;
        }
        true
    }

    pub(crate) fn complete(&self) -> bool {
        self.range == self.ranges.len()
    }
}

fn take_unused(regions: &mut Vec<SharedRegion>, idx: usize) -> Option<SharedRegion> {
    #[cfg(target_arch = "x86_64")]
    if regions[idx].sysv.as_ref().is_some_and(|seg| !seg.removed) {
        return None;
    }
    (regions[idx].mappings.is_empty() && regions[idx].owner_pd.is_none())
        .then(|| regions.swap_remove(idx))
}

/// Collect and sort all physical frames currently owned by active SHM regions.
///
/// Called once by [`destroy_user_page_directory`] **before** it disables
/// interrupts, so that the subsequent page walk can check SHM membership with
/// `binary_search` (no lock, no interrupt issues) instead of acquiring
/// `SHARED_REGIONS` on every page.
///
#[cfg(not(target_arch = "x86_64"))]
pub fn collect_sorted_shm_frames() -> Vec<PhysAddr> {
    let regions = SHARED_REGIONS.lock();
    let mut frames: Vec<PhysAddr> = regions
        .iter()
        .flat_map(|r| r.physical_frames.0.iter().copied())
        .collect();
    drop(regions);
    // Sort by raw address for O(log n) binary search during page walk.
    frames.sort_unstable_by_key(|f| f.as_u64());
    frames
}

/// Lock-free membership test used during the page walk in
/// [`destroy_user_page_directory`].  The slice must be sorted (see
/// [`collect_sorted_shm_frames`]).
#[inline]
#[cfg(not(target_arch = "x86_64"))]
pub fn is_shm_frame_sorted(sorted_frames: &[PhysAddr], frame: PhysAddr) -> bool {
    sorted_frames
        .binary_search_by_key(&frame.as_u64(), |f| f.as_u64())
        .is_ok()
}

/// Lock-free check if the shared memory lock is currently held.
pub fn is_shm_locked() -> bool {
    SHARED_REGIONS.is_locked()
}

/// Give the range of a removed mapping back to the window of an i386 Windows
/// or a position-independent Linux process (see [`find_free_shm_addr`]).
fn release_window(pd: PhysAddr, start: u64, size: u64) {
    use crate::memory::{user_vmap, vma};
    if vma::low_window(pd).0 == user_vmap::PE32_LOW || start >= user_vmap::MMAP64_BASE {
        vma::free_region64(pd, start, size);
    }
}

/// SHM addresses are shared by all threads using the same page table.
/// Try the high end first. After exhausting the arena, reuse holes. Inspect
/// PTEs too (a fork may have made private copies at these addresses).
fn find_free_shm_addr(pd: PhysAddr, regions: &[SharedRegion], size: u64) -> Option<u64> {
    use crate::memory::{user_vmap, vma};
    let limit = vma::low_window(pd).0;
    // An i386 Windows process has one window for images, heaps and SHM. Every
    // user of it is on record there, so the mapping is reserved as well.
    #[cfg(target_arch = "x86_64")]
    if limit == user_vmap::PE32_LOW {
        let start = vma::image_gap(pd, SHM_BASE, size, user_vmap::PE32_LIMIT)?;
        return vma::alloc_fixed_region64(pd, start, size).then_some(start);
    }
    // The low window of a position-independent Linux program starts where this
    // arena does. Its segments go to the other mappings above 4 GiB.
    if limit <= SHM_BASE {
        return vma::alloc_region64(pd, size);
    }
    let mappings = || {
        regions.iter().flat_map(|r| {
            r.mappings
                .iter()
                .filter(|m| m.pd == pd)
                .map(move |m| (m.vaddr, m.vaddr + r.size as u64))
        })
    };
    let high = mappings().map(|(_, end)| end).max().unwrap_or(SHM_BASE);
    for mut start in [high, SHM_BASE] {
        'candidate: while start.checked_add(size)? <= limit {
            if start < high {
                for (lo, hi) in mappings() {
                    if start < hi && lo < start + size {
                        start = hi;
                        continue 'candidate;
                    }
                }
            }
            for va in (start..start + size).step_by(FRAME_SIZE) {
                if virtual_mem::read_pte(VirtAddr::new(va)) != 0 {
                    start = va + FRAME_SIZE as u64;
                    continue 'candidate;
                }
            }
            return Some(start);
        }
        if high == SHM_BASE {
            break;
        }
    }
    None
}
