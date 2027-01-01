//! Physical frame allocator.
//!
//! Stage one tracks low RAM without writing to usable bootloader pages.
//! After the direct map is available the BSP migrates the low bitmap and
//! builds one buddy index for each populated GiB. The first 64 MiB on x86
//! stay separate for low-identity callers. Zone locks are never nested on
//! the allocation and release paths.
//!
//! Public API:
//!
//! ```ignore
//! pub enum FrameAllocPolicy { LowIdentity, Any }
//! pub fn alloc_frame() -> Option<PhysAddr>
//! pub fn alloc_frame_with(policy: FrameAllocPolicy) -> Option<PhysAddr>
//! pub fn alloc_contiguous(count: usize) -> Option<PhysAddr>
//! pub fn alloc_contiguous_with(count: usize, policy: FrameAllocPolicy) -> Option<PhysAddr>
//! pub fn alloc_frame_low() -> Option<PhysAddr>     // x86 only
//! pub fn free_frame(addr: PhysAddr)
//! pub fn reserve_frame(addr: PhysAddr)
//! pub fn free_frame_count() -> usize
//! pub fn free_frames() -> usize
//! pub fn total_frames() -> usize
//! pub fn init(boot_info: &BootInfo)            // x86_64 only
//! pub fn late_init(boot_info: &BootInfo)       // x86_64 only
//! pub fn init_arm64(ram_base: u64, ram_size: u64)
//! pub fn late_init_arm64(ram_base: u64, ram_size: u64)
//! pub fn is_allocator_locked() -> bool
//! pub fn is_allocator_locked_by_cpu(cpu: u32) -> bool
//! pub unsafe fn force_unlock_allocator()
//! ```

use crate::boot_info::BootInfo;
use crate::memory::address::PhysAddr;
use crate::memory::FRAME_SIZE;

/// Contract requested from the physical allocator.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FrameAllocPolicy {
    /// Return a frame that legacy code may safely touch as `phys as *mut`.
    ///
    /// On x86_64 this means the frame must live below the identity range that
    /// every CR3 carries. Kernel CR3 maps more, but user page directories keep
    /// only the first 64 MiB identity-mapped because 64-128 MiB is user/DLL
    /// virtual address space.
    LowIdentity,
    /// Return any RAM frame. Callers using this must access it through an
    /// explicit mapping, physmap, or a temporary alias.
    Any,
}

// ──────────────────────────────────────────────────────────────────
// Backend implementation
// ──────────────────────────────────────────────────────────────────

mod backend {
    #[cfg(target_arch = "x86_64")]
    mod sections;
    use super::*;
    use crate::boot_info::E820_TYPE_USABLE;
    use crate::memory::buddy::{BuddyZone, MAX_ORDER};
    use crate::sync::spinlock::Spinlock;
    use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    #[cfg(target_arch = "x86_64")]
    pub(in crate::memory) use sections::{configure_numa, cow_slot};
    #[cfg(all(feature = "kunit", target_arch = "x86_64"))]
    pub(crate) use sections::{test_below_4g, test_numa_locality, test_sections};

    const KERNEL_VIRT_BASE: u64 = 0xFFFF_FFFF_8000_0000;
    const KERNEL_LINK_PHYS_BASE: u64 = 0x0010_0000;

    extern "C" {
        static _kernel_end: u8;
    }

    // ── Two-stage allocator: bootmem (stage 1) → buddy (stage 2) ──
    //
    // Stage 1 (bootmem): a tiny bitmap allocator that mirrors the
    // bitmap-backend semantics: just records which frames are
    // free / allocated. No metadata is ever written into the
    // tracked frames themselves, so we don't accidentally clobber
    // boot-time live data (the bootloader's PML4, the BootInfo
    // struct, the memory map array, kernel BSS). This is the only
    // safe shape during virtual_mem::init: the bootloader CR3 is
    // still active, so any frame we touch as "free" might in fact
    // be a live page table.
    //
    // Stage 2 (buddy live): once virtual_mem::init has installed
    // the kernel's own CR3 and physmap is up, late_init migrates
    // every still-free frame from the bootmem bitmap into the
    // buddy zone's free block index. After that point all
    // alloc/free goes through the buddy.
    //
    // The transition is announced via BUDDY_LIVE; the public
    // alloc_frame / free_frame functions read it once and dispatch
    // to either bootmem or buddy.

    static BUDDY_LIVE: AtomicBool = AtomicBool::new(false);

    /// Stage-1 bootmem state. Plain bitmap, never writes into
    /// tracked frames. Only `alloc_frame`-style primitives needed:
    /// `alloc_contiguous` is rare during stage 1 (only the kernel
    /// PML4/PT setup uses it), so we don't bother with a fancy
    /// scan — the existing bitmap-backend implementation is forked
    /// inline here.
    // Stage one can allocate only from the first arena. Other sections
    // are untouched until the permanent direct mapping is installed.
    const STAGE1_MAX_MEMORY: usize = crate::memory::buddy::MAX_MEMORY;
    const STAGE1_MAX_FRAMES: usize = STAGE1_MAX_MEMORY / FRAME_SIZE;
    const STAGE1_BITMAP_BYTES: usize = STAGE1_MAX_FRAMES / 8;

    #[repr(C)]
    struct Bootmem {
        total_frames: usize,
        address_frames: usize,
        free_frames: usize,
        next_search: usize,
        bitmap: [u8; STAGE1_BITMAP_BYTES],
    }

    impl Bootmem {
        fn set_used(&mut self, frame: usize) {
            if frame >> 3 < self.bitmap.len() {
                self.bitmap[frame >> 3] |= 1u8 << (frame & 7);
            }
        }
        fn set_free(&mut self, frame: usize) {
            if frame >> 3 < self.bitmap.len() {
                self.bitmap[frame >> 3] &= !(1u8 << (frame & 7));
            }
        }
        fn is_used(&self, frame: usize) -> bool {
            if frame >> 3 < self.bitmap.len() {
                self.bitmap[frame >> 3] & (1u8 << (frame & 7)) != 0
            } else {
                true
            }
        }
    }

    static BOOTMEM: Spinlock<Bootmem> = Spinlock::new(Bootmem {
        total_frames: 0,
        address_frames: 0,
        free_frames: 0,
        next_search: 0,
        bitmap: [0u8; STAGE1_BITMAP_BYTES],
    });

    /// Each section lock protects both the buddy and free-count publication.
    /// Readers of the global counters never take allocator locks.
    #[repr(C)]
    struct LiveZone {
        inner: Spinlock<BuddyZone>,
        available: AtomicUsize,
    }

    impl LiveZone {
        const fn new() -> Self {
            Self {
                inner: Spinlock::new(BuddyZone::new()),
                available: AtomicUsize::new(0),
            }
        }

        #[inline]
        fn update<T>(&self, change: impl FnOnce(&mut BuddyZone) -> T) -> T {
            let mut zone = self.inner.lock();
            let old = zone.free_frames;
            let result = change(&mut zone);
            if !core::ptr::eq(self, &ZONE_DMA) && zone.free_frames != old {
                NORMAL_FREE.fetch_add(zone.free_frames.wrapping_sub(old), Ordering::Relaxed);
            }
            self.available.store(zone.free_frames, Ordering::Relaxed);
            result
        }
    }

    static ZONE_DMA: LiveZone = LiveZone::new();
    static ZONE_NORMAL: LiveZone = LiveZone::new();
    static TOTAL_FRAMES: AtomicUsize = AtomicUsize::new(0);

    static NORMAL_FREE: AtomicUsize = AtomicUsize::new(0);

    fn publish_zones(dma: &BuddyZone, normal: &BuddyZone, high: usize) {
        NORMAL_FREE.store(normal.free_frames + high, Ordering::Relaxed);
        ZONE_DMA.available.store(dma.free_frames, Ordering::Relaxed);
        ZONE_NORMAL
            .available
            .store(normal.free_frames, Ordering::Relaxed);
        TOTAL_FRAMES.store(
            dma.total_frames + normal.total_frames + high,
            Ordering::Relaxed,
        );
        BUDDY_LIVE.store(true, Ordering::Release);
    }

    /// Legacy phys-as-virt callers must stay below the identity range that every
    /// CR3 carries. Kernel CR3 maps 128 MiB, but user page directories copy only
    /// the first 64 MiB because 64-128 MiB is reserved for DLL/user mappings.
    /// Syscalls and IRQs can run under a user CR3, so raw physical pointers are
    /// only universally safe below 64 MiB.
    #[cfg(target_arch = "x86_64")]
    const LOW_MAX_FRAME: usize = (64 * 1024 * 1024) / FRAME_SIZE;
    #[cfg(target_arch = "aarch64")]
    const LOW_MAX_FRAME: usize = usize::MAX;

    // Bulk operations on the bootmem bitmap. Never extend a firmware
    // range to a partial page or past the stage-1 memory limit.
    fn mark_usable(bitmap: &mut [u8], mut start: usize, end: usize) {
        while start < end && start % 8 != 0 {
            bitmap[start / 8] &= !(1 << (start % 8));
            start += 1;
        }
        if start < end {
            bitmap[start / 8..end / 8].fill(0);
            for f in (end & !7)..end {
                bitmap[f / 8] &= !(1 << (f % 8));
            }
        }
    }

    // Most firmware ranges span thousands of pages. Skip homogeneous
    // 64-frame groups, retaining bit-level handling at the boundaries.
    fn next_free_run(bitmap: &[u8], from: usize, limit: usize) -> Option<(usize, usize)> {
        let mut start = from;
        while start < limit {
            let at = start & 7;
            if at == 0 && start + 64 <= limit && bitmap[start / 8..start / 8 + 8] == [0xff; 8] {
                start += 64;
                continue;
            }
            let used = bitmap[start / 8] >> at;
            if used & 1 == 0 {
                break;
            }
            start += used.trailing_ones() as usize;
        }
        if start >= limit {
            return None;
        }
        let mut end = start;
        while end < limit {
            let at = end & 7;
            if at == 0 && end + 64 <= limit && bitmap[end / 8..end / 8 + 8] == [0; 8] {
                end += 64;
                continue;
            }
            let used = bitmap[end / 8] >> at;
            if used & 1 != 0 {
                break;
            }
            end += (used.trailing_zeros() as usize).min(8 - at);
        }
        Some((start, end.min(limit)))
    }

    fn framebuffer(boot_info: &BootInfo) -> (u64, u64) {
        let fb_addr32 =
            unsafe { core::ptr::addr_of!((*boot_info).framebuffer_addr).read_unaligned() } as u64;
        let fb_addr64 =
            unsafe { core::ptr::addr_of!((*boot_info).framebuffer_addr64).read_unaligned() };
        let boot_mode = unsafe { core::ptr::addr_of!((*boot_info).boot_mode).read_unaligned() };
        let fb_addr = if boot_mode == 1 && fb_addr64 != 0 {
            fb_addr64
        } else {
            fb_addr32
        };
        let fb_pitch =
            unsafe { core::ptr::addr_of!((*boot_info).framebuffer_pitch).read_unaligned() } as u64;
        let fb_height =
            unsafe { core::ptr::addr_of!((*boot_info).framebuffer_height).read_unaligned() } as u64;
        let fb_size = fb_pitch.saturating_mul(fb_height);
        (fb_addr, fb_addr.saturating_add(fb_size))
    }

    /// Stage 1 (bootmem): mirror the bitmap-backend init exactly.
    /// Mark every USABLE frame free in the bootmem bitmap, then
    /// reserve the first 2 MiB and the kernel image. DO NOT touch
    /// the buddy zone yet — its add_free_region writes into freed
    /// pages, and we cannot guarantee yet that any specific page
    /// isn't a live bootloader artefact (PML4, ACPI tables, etc).
    pub fn init(boot_info: &BootInfo) {
        let memory_map = unsafe { boot_info.memory_map() };
        let mut bm = BOOTMEM.lock();

        let mut max_usable_addr: u64 = 0;
        for entry in memory_map {
            if entry.entry_type == E820_TYPE_USABLE {
                let end = entry.base_addr.saturating_add(entry.length);
                if end > max_usable_addr {
                    max_usable_addr = end;
                }
            }
        }
        if max_usable_addr > STAGE1_MAX_MEMORY as u64 {
            max_usable_addr = STAGE1_MAX_MEMORY as u64;
        }
        bm.address_frames = (max_usable_addr as usize) / FRAME_SIZE;

        let bitmap_bytes = bm.address_frames.div_ceil(8);
        let bitmap = &mut bm.bitmap[..bitmap_bytes];
        bitmap.fill(0xff);
        for entry in memory_map {
            if entry.entry_type != E820_TYPE_USABLE || entry.base_addr >= max_usable_addr {
                continue;
            }
            let start = PhysAddr::new(entry.base_addr)
                .frame_align_up()
                .frame_index();
            let end = entry
                .base_addr
                .saturating_add(entry.length)
                .min(max_usable_addr);
            mark_usable(bitmap, start, end as usize / FRAME_SIZE);
        }
        // Count each usable frame once even if two E820 ranges overlap.
        bm.total_frames = bitmap.iter().map(|b| b.count_zeros() as usize).sum();
        bm.free_frames = bm.total_frames;

        // Reserve first 2 MiB.
        let first_mb_frames = (2 * 1024 * 1024) / FRAME_SIZE;
        for frame in 0..first_mb_frames {
            if !bm.is_used(frame) {
                bm.set_used(frame);
                bm.free_frames -= 1;
            }
        }

        // Reserve kernel image, including linker-only sections such as BSS and
        // the boot stack. BIOS loads at the link-time 1 MiB LMA; UEFI may load
        // the same flat image elsewhere, so translate linker physical offsets
        // by the actual BootInfo load address.
        let kernel_start_phys = boot_info.kernel_phys_start as u64;
        let kernel_phys_offset = kernel_start_phys.saturating_sub(KERNEL_LINK_PHYS_BASE);
        let linker_kernel_end_phys =
            unsafe { (&_kernel_end as *const u8 as u64) - KERNEL_VIRT_BASE };
        let relocated_kernel_end_phys = kernel_phys_offset + linker_kernel_end_phys;
        let kernel_end_phys = relocated_kernel_end_phys.max(boot_info.kernel_phys_end as u64);
        let ks = PhysAddr::new(kernel_start_phys)
            .frame_align_down()
            .frame_index();
        let ke = PhysAddr::new(kernel_end_phys)
            .frame_align_up()
            .frame_index();
        for frame in ks..ke {
            if frame < STAGE1_MAX_FRAMES && !bm.is_used(frame) {
                bm.set_used(frame);
                bm.free_frames -= 1;
            }
        }

        // Reserve the boot framebuffer even when firmware reports its pages as
        // reclaimable/usable after ExitBootServices. OVMF can expose GOP memory
        // in a way that is not protected by the E820 conversion above; if the
        // buddy later assigns these frames to another owner, normal framebuffer
        // drawing overwrites that owner's data.
        let (fb_addr, fb_end) = framebuffer(boot_info);
        let fb_size = fb_end.saturating_sub(fb_addr);
        if fb_addr != 0 && fb_size != 0 {
            let fs = PhysAddr::new(fb_addr).frame_align_down().frame_index();
            let fe = PhysAddr::new(fb_addr.saturating_add(fb_size))
                .frame_align_up()
                .frame_index();
            for frame in fs..fe {
                if frame < STAGE1_MAX_FRAMES && !bm.is_used(frame) {
                    bm.set_used(frame);
                    bm.free_frames -= 1;
                }
            }
        }

        let total_mib = bm.total_frames * FRAME_SIZE / (1024 * 1024);
        let free_mib = bm.free_frames * FRAME_SIZE / (1024 * 1024);
        let kern_start_val = kernel_start_phys;
        let kern_end_val = kernel_end_phys;
        let fb_start_val = fb_addr;
        let fb_end_val = fb_addr.saturating_add(fb_size);
        drop(bm);

        crate::serial_verbose_println!(
            "Reserving kernel region: {:#010x} - {:#010x} [buddy bootmem]",
            kern_start_val,
            kern_end_val
        );
        if fb_start_val != 0 && fb_end_val > fb_start_val {
            crate::serial_verbose_println!(
                "Reserving framebuffer region: {:#010x} - {:#010x} [buddy bootmem]",
                fb_start_val,
                fb_end_val
            );
        }
        crate::serial_verbose_println!(
            "Physical memory: {} MiB total, {} MiB free [buddy bootmem]",
            total_mib,
            free_mib
        );
    }

    /// Stage 2 (buddy live): physmap is up. Walk the bootmem bitmap
    /// and migrate every still-free frame into the buddy zone. The
    /// frames that virtual_mem::init / physmap::init pulled from
    /// bootmem during stage 1 are now marked used in the bitmap and
    /// won't be re-introduced as free.
    ///
    /// We migrate in contiguous runs: scan the bitmap for stretches
    /// of consecutive free frames and call BuddyZone::add_free_region
    /// once per run. add_free_region splits each run into the
    /// largest aligned power-of-two blocks.
    pub fn late_init(boot_info: &BootInfo) {
        late_init_common(Some(boot_info));
    }

    fn late_init_common(boot_info: Option<&BootInfo>) {
        let mut bm = BOOTMEM.lock();
        let limit = bm.address_frames;
        // The BSP holds BOOTMEM until publication. Keep the two buddy
        // locks out of the scan, and acquire only the zone being updated.
        let mut from = 0;
        while let Some((start, end)) = next_free_run(&bm.bitmap, from, limit) {
            if start < LOW_MAX_FRAME {
                ZONE_DMA
                    .inner
                    .lock()
                    .add_free_region(start, end.min(LOW_MAX_FRAME));
            }
            if end > LOW_MAX_FRAME {
                ZONE_NORMAL
                    .inner
                    .lock()
                    .add_free_region(start.max(LOW_MAX_FRAME), end);
            }
            from = end;
        }
        bm.bitmap[..limit.div_ceil(8)].fill(0xff);
        bm.free_frames = 0;

        #[cfg(target_arch = "x86_64")]
        let high = sections::init(boot_info.unwrap(), &mut bm.bitmap);
        #[cfg(not(target_arch = "x86_64"))]
        let high = 0;
        let (dma, normal) = {
            let zd = ZONE_DMA.inner.lock();
            let zn = ZONE_NORMAL.inner.lock();
            publish_zones(&zd, &zn, high);
            (zd.free_frames, zn.free_frames + high)
        };
        drop(bm);
        crate::serial_verbose_println!(
            "Physical memory: migrated {} MiB into buddy (DMA {} MiB / NORMAL {} MiB) [buddy live]",
            (dma + normal) * FRAME_SIZE / (1024 * 1024),
            dma * FRAME_SIZE / (1024 * 1024),
            normal * FRAME_SIZE / (1024 * 1024)
        );
    }

    pub fn init_arm64(ram_base: u64, ram_size: u64) {
        const ARM64_PHYS_TO_VIRT: u64 = 0xFFFF_0000_4000_0000;
        let ram_end = ram_base + ram_size;
        let start_frame = (ram_base as usize) / FRAME_SIZE;
        let end_frame = (ram_end as usize) / FRAME_SIZE;

        let mut bm = BOOTMEM.lock();
        bm.total_frames = (ram_size as usize) / FRAME_SIZE;
        bm.address_frames = end_frame.min(STAGE1_MAX_FRAMES);
        bm.free_frames = 0;

        let bitmap_bytes = (bm.address_frames + 7) / 8;
        for byte in bm.bitmap[..bitmap_bytes].iter_mut() {
            *byte = 0xFF;
        }
        for frame in start_frame..end_frame {
            if frame < STAGE1_MAX_FRAMES {
                bm.set_free(frame);
                bm.free_frames += 1;
            }
        }

        let kernel_end_virt = unsafe { &_kernel_end as *const u8 as u64 };
        let kernel_end_phys = kernel_end_virt - ARM64_PHYS_TO_VIRT;
        let kernel_end_frame = ((kernel_end_phys as usize) + FRAME_SIZE - 1) / FRAME_SIZE;
        for frame in start_frame..kernel_end_frame {
            if frame < STAGE1_MAX_FRAMES && !bm.is_used(frame) {
                bm.set_used(frame);
                bm.free_frames -= 1;
            }
        }
        bm.next_search = kernel_end_frame;

        let free_mib = bm.free_frames * FRAME_SIZE / (1024 * 1024);
        drop(bm);
        crate::serial_verbose_println!(
            "Physical memory: {} MiB RAM ({:#010x}-{:#010x}), {} MiB free [buddy bootmem]",
            ram_size / (1024 * 1024),
            ram_base,
            ram_end,
            free_mib
        );
    }

    pub fn late_init_arm64(_ram_base: u64, _ram_size: u64) {
        // Reuse the x86 migration logic — bootmem layout is the same.
        late_init_common(None);
    }

    #[inline]
    fn frame_to_phys(frame: usize) -> PhysAddr {
        PhysAddr::new((frame * FRAME_SIZE) as u64)
    }

    #[inline]
    fn bootmem_limit_for(policy: FrameAllocPolicy, address_frames: usize) -> usize {
        match policy {
            FrameAllocPolicy::LowIdentity => address_frames.min(LOW_MAX_FRAME),
            FrameAllocPolicy::Any => address_frames,
        }
        .min(STAGE1_MAX_FRAMES)
    }

    /// Bootmem alloc_frame: simple next-fit linear scan over the stage-1
    /// bitmap. Used until BUDDY_LIVE flips. The policy is still honoured here
    /// so the public low-memory contract does not change during boot.
    fn bootmem_alloc_frame_with(policy: FrameAllocPolicy) -> Option<usize> {
        let mut bm = BOOTMEM.lock();
        let limit = bootmem_limit_for(policy, bm.address_frames);
        if bm.free_frames == 0 {
            return None;
        }
        let start = bm.next_search.min(limit);
        for i in start..limit {
            if !bm.is_used(i) {
                bm.set_used(i);
                bm.free_frames -= 1;
                bm.next_search = i + 1;
                return Some(i);
            }
        }
        for i in 0..start {
            if !bm.is_used(i) {
                bm.set_used(i);
                bm.free_frames -= 1;
                bm.next_search = i + 1;
                return Some(i);
            }
        }
        None
    }

    fn bootmem_alloc_contiguous_with(count: usize, policy: FrameAllocPolicy) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let mut bm = BOOTMEM.lock();
        let limit = bootmem_limit_for(policy, bm.address_frames);
        let mut run_start = 0usize;
        let mut run_len = 0usize;
        for i in 0..limit {
            if !bm.is_used(i) {
                if run_len == 0 {
                    run_start = i;
                }
                run_len += 1;
                if run_len >= count {
                    for j in run_start..run_start + count {
                        bm.set_used(j);
                        bm.free_frames -= 1;
                    }
                    return Some(run_start);
                }
            } else {
                run_len = 0;
            }
        }
        None
    }

    fn bootmem_free_frame(frame: usize) {
        let mut bm = BOOTMEM.lock();
        if bm.is_used(frame) {
            bm.set_free(frame);
            bm.free_frames += 1;
            if frame < bm.next_search {
                bm.next_search = frame;
            }
        }
    }

    #[inline]
    fn allocate_normal(count: usize) -> Option<PhysAddr> {
        #[cfg(target_arch = "x86_64")]
        return sections::allocate(count).map(frame_to_phys);
        #[cfg(not(target_arch = "x86_64"))]
        ZONE_NORMAL
            .update(|z| z.alloc_contiguous(count))
            .map(frame_to_phys)
    }

    fn zones() -> impl Iterator<Item = &'static LiveZone> {
        #[cfg(target_arch = "x86_64")]
        let normal = sections::all();
        #[cfg(not(target_arch = "x86_64"))]
        let normal = core::iter::once(&ZONE_NORMAL);
        core::iter::once(&ZONE_DMA).chain(normal)
    }

    fn owner(frame: usize) -> Option<&'static LiveZone> {
        if frame < LOW_MAX_FRAME {
            return Some(&ZONE_DMA);
        }
        #[cfg(target_arch = "x86_64")]
        return sections::zone(frame / STAGE1_MAX_FRAMES);
        #[cfg(not(target_arch = "x86_64"))]
        Some(&ZONE_NORMAL)
    }

    /// Reclaim clean read-cache pages before hitting the pager's reserve.
    /// Called only outside the zone locks. Each pass is bounded and does
    /// not allocate, write dirty pages or wait for I/O.
    #[inline]
    fn reclaim_if_low(count: usize) {
        #[cfg(target_arch = "x86_64")]
        if NORMAL_FREE.load(Ordering::Relaxed) < 24 * 1024 {
            for _ in 0..count.div_ceil(16).min(8) {
                if !crate::fs::blockcache::large_reads::reclaim()
                    && !crate::task::loader::reclaim_images()
                    && !crate::fs::vfs::mapped::reclaim()
                {
                    break;
                }
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn try_cache_run(count: usize) -> Option<PhysAddr> {
        if !BUDDY_LIVE.load(Ordering::Acquire) || NORMAL_FREE.load(Ordering::Relaxed) < 64 * 1024 {
            return None;
        }
        allocate_normal(count)
    }

    pub fn alloc_frame_with(policy: FrameAllocPolicy) -> Option<PhysAddr> {
        if BUDDY_LIVE.load(Ordering::Acquire) {
            match policy {
                FrameAllocPolicy::LowIdentity => {
                    // Legacy default: callers may dereference `phys as *mut`
                    // under a user CR3, so never silently fall back above
                    // LOW_MAX_FRAME.
                    ZONE_DMA.update(|z| z.alloc_frame()).map(frame_to_phys)
                }
                FrameAllocPolicy::Any => {
                    reclaim_if_low(1);
                    let normal = allocate_normal(1);
                    if normal.is_some() {
                        return normal;
                    }
                    let last = ZONE_DMA.update(|z| z.alloc_frame()).map(frame_to_phys);
                    if last.is_none() {
                        crate::memory::shortage::missed();
                    }
                    last
                }
            }
        } else {
            bootmem_alloc_frame_with(policy).map(frame_to_phys)
        }
    }

    pub fn alloc_frame() -> Option<PhysAddr> {
        alloc_frame_with(FrameAllocPolicy::LowIdentity)
    }

    pub fn alloc_frame_low() -> Option<PhysAddr> {
        alloc_frame_with(FrameAllocPolicy::LowIdentity)
    }

    pub fn alloc_contiguous_with(count: usize, policy: FrameAllocPolicy) -> Option<PhysAddr> {
        if count == 0 {
            return None;
        }
        if BUDDY_LIVE.load(Ordering::Acquire) {
            if count > (1usize << MAX_ORDER) {
                return None;
            }
            match policy {
                FrameAllocPolicy::LowIdentity => {
                    // Legacy default: contiguous callers are mostly DMA rings,
                    // bounce buffers, and raw phys pointers.
                    ZONE_DMA
                        .update(|z| z.alloc_contiguous(count))
                        .map(frame_to_phys)
                }
                FrameAllocPolicy::Any => {
                    reclaim_if_low(count);
                    let normal = allocate_normal(count);
                    if normal.is_some() {
                        return normal;
                    }
                    ZONE_DMA
                        .update(|z| z.alloc_contiguous(count))
                        .map(frame_to_phys)
                }
            }
        } else {
            bootmem_alloc_contiguous_with(count, policy).map(frame_to_phys)
        }
    }

    pub fn alloc_contiguous(count: usize) -> Option<PhysAddr> {
        alloc_contiguous_with(count, FrameAllocPolicy::LowIdentity)
    }

    /// Below 4 GiB, and in the scarce identity range only if nothing else is left.
    #[cfg(target_arch = "x86_64")]
    pub fn alloc_contiguous_below_4g(count: usize) -> Option<PhysAddr> {
        if count == 0 || count > (1usize << MAX_ORDER) || !BUDDY_LIVE.load(Ordering::Acquire) {
            return None;
        }
        reclaim_if_low(count);
        sections::allocate_below_4g(count)
            .map(frame_to_phys)
            .or_else(|| alloc_contiguous_with(count, FrameAllocPolicy::LowIdentity))
    }

    pub fn free_frame(addr: PhysAddr) {
        if !addr.is_frame_aligned() {
            crate::serial_verbose_println!(
                "  WARN: free_frame ignored unaligned phys={:#x}",
                addr.as_u64()
            );
            return;
        }
        let frame = addr.frame_index();
        if BUDDY_LIVE.load(Ordering::Acquire) {
            if let Some(zone) = owner(frame) {
                zone.update(|z| z.free_frame(frame % STAGE1_MAX_FRAMES));
            }
        } else {
            bootmem_free_frame(frame);
        }
    }

    /// Small stack buffer for a page-table teardown. A batch contains
    /// frames from one zone only, so no path takes both locks. Keep each
    /// IRQ-off interval bounded even when destroying a multi-GiB mapping.
    pub(crate) struct FrameRelease {
        frames: [usize; 16],
        count: usize,
    }

    impl FrameRelease {
        pub const fn new() -> Self {
            Self {
                frames: [0; 16],
                count: 0,
            }
        }

        pub fn push(&mut self, frame: PhysAddr) {
            if !BUDDY_LIVE.load(Ordering::Acquire) || !frame.is_frame_aligned() {
                free_frame(frame);
                return;
            }
            let idx = frame.frame_index();
            if self.count > 0
                && ((idx < LOW_MAX_FRAME) != (self.frames[0] < LOW_MAX_FRAME)
                    || idx / STAGE1_MAX_FRAMES != self.frames[0] / STAGE1_MAX_FRAMES)
            {
                self.flush();
            }
            self.frames[self.count] = idx;
            self.count += 1;
            if self.count == self.frames.len() {
                self.flush();
            }
        }

        fn flush(&mut self) {
            if self.count == 0 {
                return;
            }
            if let Some(zone) = owner(self.frames[0]) {
                zone.update(|z| {
                    for &frame in &self.frames[..self.count] {
                        z.free_frame(frame % STAGE1_MAX_FRAMES);
                    }
                });
            }
            self.count = 0;
        }
    }

    impl Drop for FrameRelease {
        fn drop(&mut self) {
            self.flush();
        }
    }

    pub fn reserve_frame(addr: PhysAddr) {
        if !addr.is_frame_aligned() {
            crate::serial_verbose_println!(
                "  WARN: reserve_frame ignored unaligned phys={:#x}",
                addr.as_u64()
            );
            return;
        }
        let frame = addr.frame_index();
        if BUDDY_LIVE.load(Ordering::Acquire) {
            if let Some(zone) = owner(frame) {
                zone.update(|z| z.reserve_frame(frame % STAGE1_MAX_FRAMES));
            }
        } else {
            let mut bm = BOOTMEM.lock();
            if frame < STAGE1_MAX_FRAMES && !bm.is_used(frame) {
                bm.set_used(frame);
                bm.free_frames -= 1;
            }
        }
    }

    pub(super) fn try_normal_batch(count: usize) -> Option<PhysAddr> {
        if !BUDDY_LIVE.load(Ordering::Acquire) {
            return None;
        }
        reclaim_if_low(count);
        allocate_normal(count)
    }

    pub fn free_frame_count() -> usize {
        if BUDDY_LIVE.load(Ordering::Acquire) {
            ZONE_DMA.available.load(Ordering::Relaxed) + NORMAL_FREE.load(Ordering::Relaxed)
        } else {
            BOOTMEM.lock().free_frames
        }
    }

    pub fn total_frames() -> usize {
        if BUDDY_LIVE.load(Ordering::Acquire) {
            TOTAL_FRAMES.load(Ordering::Relaxed)
        } else {
            BOOTMEM.lock().total_frames
        }
    }

    pub fn is_allocator_locked() -> bool {
        if BUDDY_LIVE.load(Ordering::Acquire) {
            zones().any(|z| z.inner.is_locked())
        } else {
            BOOTMEM.is_locked()
        }
    }
    pub fn is_allocator_locked_by_cpu(cpu: u32) -> bool {
        if BUDDY_LIVE.load(Ordering::Acquire) {
            zones().any(|z| z.inner.is_held_by_cpu(cpu))
        } else {
            BOOTMEM.is_held_by_cpu(cpu)
        }
    }
    pub unsafe fn force_unlock_allocator() {
        force_unlock_owned(crate::arch::hal::cpu_id() as u32);
    }

    unsafe fn force_unlock_owned(cpu: u32) {
        // The faulting CPU may own just one of the zones. Releasing the
        // other CPU's lock would expose an unfinished index mutation.
        if BUDDY_LIVE.load(Ordering::Acquire) {
            for zone in zones() {
                if zone.inner.is_held_by_cpu(cpu) {
                    zone.inner.force_unlock();
                }
            }
        } else if BOOTMEM.is_held_by_cpu(cpu) {
            BOOTMEM.force_unlock();
        }
    }

    #[cfg(feature = "kunit")]
    pub(crate) fn test_bootmem_runs(ctx: &mut crate::kunit::TestContext) {
        let mut valid = true;
        for start in 0..=32 {
            for end in start..=32 {
                let mut bits = [0xffu8; 4];
                mark_usable(&mut bits, start, end);
                mark_usable(&mut bits, 13, 19);
                for limit in 0..=32 {
                    let mut migrated = 0u32;
                    let mut from = 0;
                    while let Some((lo, hi)) = next_free_run(&bits, from, limit) {
                        if lo < from || hi <= lo || hi > limit {
                            valid = false;
                            break;
                        }
                        for f in lo..hi {
                            migrated |= 1 << f;
                        }
                        from = hi;
                    }
                    for f in 0..32 {
                        let expected =
                            f < limit && ((start..end).contains(&f) || (13..19).contains(&f));
                        valid &= (migrated & (1 << f) != 0) == expected;
                    }
                }
            }
        }
        ctx.expect_true(
            valid,
            "overlapping ranges, holes, unaligned ends and limits",
        );

        let mut wide = [0xffu8; 34];
        mark_usable(&mut wide, 67, 246);
        mark_usable(&mut wide, 251, 272);
        ctx.expect_eq(
            next_free_run(&wide, 0, 272),
            Some((67, 246)),
            "skip full words",
        );
        ctx.expect_eq(
            next_free_run(&wide, 70, 201),
            Some((70, 201)),
            "clip partial word",
        );
        ctx.expect_eq(
            next_free_run(&wide, 246, 272),
            Some((251, 272)),
            "tail after hole",
        );
        ctx.expect_eq(
            next_free_run(&wide, 0, 64),
            None,
            "exactly one reserved word",
        );
    }

    #[cfg(feature = "kunit")]
    pub(crate) fn counters_match() -> bool {
        let higher: usize = zones()
            .skip(2)
            .map(|zone| zone.inner.lock().free_frames)
            .sum();
        let capacity: usize = zones()
            .skip(2)
            .map(|zone| zone.inner.lock().total_frames)
            .sum();
        let dma = ZONE_DMA.inner.lock();
        let normal = ZONE_NORMAL.inner.lock();
        // Unit tests run before AP startup. Recovery for a different CPU
        // must leave both current guards untouched.
        let cpu = crate::arch::hal::cpu_id() as u32;
        unsafe { force_unlock_owned(cpu + 1) };
        ZONE_DMA.inner.is_held_by_cpu(cpu)
            && ZONE_NORMAL.inner.is_held_by_cpu(cpu)
            && free_frame_count() == dma.free_frames + normal.free_frames + higher
            && total_frames() == dma.total_frames + normal.total_frames + capacity
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) use backend::try_cache_run;
pub(crate) use backend::FrameRelease;
#[cfg(target_arch = "x86_64")]
pub(in crate::memory) use backend::{configure_numa, cow_slot};

#[cfg(feature = "kunit")]
pub(crate) use backend::{counters_match, test_bootmem_runs};

// ──────────────────────────────────────────────────────────────────
// Public API
// ──────────────────────────────────────────────────────────────────

#[cfg(target_arch = "x86_64")]
pub fn init(boot_info: &BootInfo) {
    backend::init(boot_info);
}

#[cfg(target_arch = "x86_64")]
pub fn late_init(boot_info: &BootInfo) {
    backend::late_init(boot_info);
}

#[cfg(target_arch = "aarch64")]
pub fn init_arm64(ram_base: u64, ram_size: u64) {
    backend::init_arm64(ram_base, ram_size);
}

#[cfg(target_arch = "aarch64")]
pub fn late_init_arm64(ram_base: u64, ram_size: u64) {
    backend::late_init_arm64(ram_base, ram_size);
}

/// Obtain ordinary, individually freeable user pages in small runs. This
/// amortises the zone lock when loading stacks and libraries. Never consume
/// scarce low DMA memory just because the normal zone is fragmented.
pub(crate) struct UserFrames {
    remaining: u64,
    next: u64,
    buffered: usize,
}

impl UserFrames {
    pub fn new(remaining: u64) -> Self {
        Self {
            remaining,
            next: 0,
            buffered: 0,
        }
    }

    pub fn take(&mut self) -> Option<PhysAddr> {
        if self.remaining == 0 {
            return None;
        }
        let count = self.remaining.min(32) as usize;
        self.remaining -= 1;
        if self.buffered == 0 {
            if count == 1 {
                return alloc_frame_with(FrameAllocPolicy::Any);
            }
            let Some(first) = backend::try_normal_batch(count) else {
                return alloc_frame_with(FrameAllocPolicy::Any);
            };
            self.next = first.as_u64();
            self.buffered = count;
        }
        let frame = PhysAddr::new(self.next);
        self.next += FRAME_SIZE as u64;
        self.buffered -= 1;
        Some(frame)
    }
}

impl Drop for UserFrames {
    fn drop(&mut self) {
        // Partial mapping failure: the caller owns only the pages it took.
        for i in 0..self.buffered {
            free_frame(PhysAddr::new(self.next + (i * FRAME_SIZE) as u64));
        }
    }
}

#[inline]
pub fn alloc_frame() -> Option<PhysAddr> {
    backend::alloc_frame()
}

#[inline]
pub fn alloc_frame_with(policy: FrameAllocPolicy) -> Option<PhysAddr> {
    backend::alloc_frame_with(policy)
}

#[inline]
pub fn alloc_frame_low() -> Option<PhysAddr> {
    alloc_frame_with(FrameAllocPolicy::LowIdentity)
}

#[inline]
pub fn alloc_contiguous(count: usize) -> Option<PhysAddr> {
    backend::alloc_contiguous(count)
}

#[inline]
pub fn alloc_contiguous_with(count: usize, policy: FrameAllocPolicy) -> Option<PhysAddr> {
    backend::alloc_contiguous_with(count, policy)
}

/// For devices that cannot address more, whatever the size of the memory.
#[cfg(target_arch = "x86_64")]
#[inline]
pub fn alloc_contiguous_below_4g(count: usize) -> Option<PhysAddr> {
    backend::alloc_contiguous_below_4g(count)
}

#[inline]
pub fn free_frame(addr: PhysAddr) {
    backend::free_frame(addr)
}

#[inline]
pub fn reserve_frame(addr: PhysAddr) {
    backend::reserve_frame(addr)
}

#[inline]
pub fn free_frame_count() -> usize {
    backend::free_frame_count()
}

#[inline]
pub fn total_frames() -> usize {
    backend::total_frames()
}

#[inline]
pub fn free_frames() -> usize {
    backend::free_frame_count()
}

#[inline]
pub fn is_allocator_locked() -> bool {
    backend::is_allocator_locked()
}

#[inline]
pub fn is_allocator_locked_by_cpu(cpu: u32) -> bool {
    backend::is_allocator_locked_by_cpu(cpu)
}

#[inline]
pub unsafe fn force_unlock_allocator() {
    backend::force_unlock_allocator()
}

#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) use backend::{test_below_4g, test_numa_locality, test_sections};
