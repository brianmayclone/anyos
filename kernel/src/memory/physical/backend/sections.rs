//! Each populated GiB is an independent buddy arena. Zone zero and DMA have
//! static storage because the early boot code still runs without a heap.
//! Higher sections keep their index and CoW references in their own RAM.
//! Each hole uses one null pointer, even on machines with large PCI windows.

use super::*;
use crate::memory::{buddy, numa, physmap};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicPtr, AtomicU8};

const FRAMES: usize = buddy::MAX_FRAMES;
const MAX_SECTIONS: usize = physmap::MAX_PHYSMAP_BYTES as usize / buddy::MAX_MEMORY;
const _: () = assert!(FRAMES == STAGE1_MAX_FRAMES);

#[repr(C)]
struct Section {
    zone: LiveZone,
    refs: [AtomicU8; FRAMES],
}

const METADATA: usize = core::mem::size_of::<Section>().div_ceil(FRAME_SIZE);
const _: () = assert!(core::mem::align_of::<Section>() <= FRAME_SIZE);
static HIGH: [AtomicPtr<Section>; MAX_SECTIONS] =
    [const { AtomicPtr::new(core::ptr::null_mut()) }; MAX_SECTIONS];
static LOW_REFS: [AtomicU8; FRAMES] = [const { AtomicU8::new(0) }; FRAMES];
static LIMIT: AtomicUsize = AtomicUsize::new(1);

fn section(index: usize) -> Option<&'static Section> {
    // All pointers refer to permanently pinned metadata published by the BSP.
    unsafe { HIGH.get(index)?.load(Ordering::Acquire).as_ref() }
}

pub(super) fn zone(index: usize) -> Option<&'static LiveZone> {
    if index == 0 {
        Some(&ZONE_NORMAL)
    } else {
        Some(&section(index)?.zone)
    }
}

pub(super) fn all() -> impl Iterator<Item = &'static LiveZone> {
    (0..LIMIT.load(Ordering::Relaxed)).filter_map(zone)
}

pub(in crate::memory) fn cow_slot(frame: usize) -> Option<&'static AtomicU8> {
    let index = frame / FRAMES;
    if index == 0 {
        Some(&LOW_REFS[frame])
    } else {
        Some(&section(index)?.refs[frame % FRAMES])
    }
}

/// An exclusive range, clipped before subtracting the base. Firmware may
/// describe an overlapping usable region twice or end it on a partial page.
fn clip(base: usize, start: usize, end: usize) -> core::ops::Range<usize> {
    start.saturating_sub(base).min(FRAMES)..end.saturating_sub(base).min(FRAMES)
}

/// The caller owns the boot bitmap exclusively. Reuse it as scratch after
/// the first GiB has migrated. No heap and no secondary CPUs at this point.
pub(super) fn init(boot: &BootInfo, bitmap: &mut [u8]) -> usize {
    let count = (physmap::limit() as usize)
        .div_ceil(buddy::MAX_MEMORY)
        .min(MAX_SECTIONS);
    let entries = unsafe { boot.memory_map() };
    let (fb_start, fb_end) = framebuffer(boot);
    let mut total = 0;
    for index in 1..count {
        let base = index * FRAMES;
        bitmap.fill(0xff);
        for e in entries {
            if e.entry_type != E820_TYPE_USABLE {
                continue;
            }
            let start = (e.base_addr as usize).div_ceil(FRAME_SIZE);
            let end = e.base_addr.saturating_add(e.length) as usize / FRAME_SIZE;
            let run = clip(base, start, end);
            mark_usable(bitmap, run.start, run.end);
        }
        // A more specific reservation takes precedence over a usable range.
        for e in entries {
            if e.entry_type == E820_TYPE_USABLE {
                continue;
            }
            let start = e.base_addr as usize / FRAME_SIZE;
            let end = (e.base_addr.saturating_add(e.length) as usize).div_ceil(FRAME_SIZE);
            reserve(bitmap, clip(base, start, end));
        }
        reserve(
            bitmap,
            clip(
                base,
                fb_start as usize / FRAME_SIZE,
                (fb_end as usize).div_ceil(FRAME_SIZE),
            ),
        );
        let mut from = 0;
        let mut metadata = None;
        while let Some((start, end)) = next_free_run(bitmap, from, FRAMES) {
            if end - start >= METADATA {
                metadata = Some(end - METADATA);
                break;
            }
            from = end;
        }
        let Some(at) = metadata else {
            continue;
        };
        reserve(bitmap, at..at + METADATA);
        let ptr = physmap::phys_to_virt(frame_to_phys(base + at))
            .expect("section outside direct map")
            .cast::<Section>();
        // Spinlock uses zero for unlocked. LiveZone::new(), BuddyZone::new()
        // and AtomicU8::new(0) all have all-zero representations. Initialize
        // in place, never materializing a half-MiB value on the boot stack.
        unsafe { ptr.write_bytes(0, 1) };
        let section = unsafe { &*ptr };
        let mut buddy = section.zone.inner.lock();
        from = 0;
        while let Some((start, end)) = next_free_run(bitmap, from, FRAMES) {
            buddy.add_free_region(start, end);
            from = end;
        }
        total += buddy.free_frames;
        section
            .zone
            .available
            .store(buddy.free_frames, Ordering::Relaxed);
        drop(buddy);
        HIGH[index].store(ptr, Ordering::Release);
    }
    LIMIT.store(count.max(1), Ordering::Release);
    total
}

fn reserve(bitmap: &mut [u8], run: core::ops::Range<usize>) {
    if run.is_empty() {
        return;
    }
    let mut start = run.start;
    while start < run.end && start % 8 != 0 {
        bitmap[start / 8] |= 1 << (start % 8);
        start += 1;
    }
    if start == run.end {
        return;
    }
    bitmap[start / 8..run.end / 8].fill(0xff);
    for f in (run.end & !7)..run.end {
        bitmap[f / 8] |= 1 << (f % 8);
    }
}

struct Order {
    indices: Vec<usize>,
    local: usize,
}

static ORDERS: AtomicPtr<Vec<Order>> = AtomicPtr::new(core::ptr::null_mut());

/// Keep the fast path free of SRAT searches, sorting and heap allocations.
pub(in crate::memory) fn configure_numa() {
    let count = numa::node_count();
    let mut regions = Vec::new();
    for index in (0..LIMIT.load(Ordering::Acquire)).rev() {
        if zone(index).is_none() {
            continue;
        }
        let base = (index * buddy::MAX_MEMORY) as u64;
        regions.push((
            index,
            numa::section_node(base, base + buddy::MAX_MEMORY as u64),
        ));
    }
    let mut orders = Vec::with_capacity(count);
    for src in 0..count {
        let mut sorted = regions.clone();
        sorted.sort_unstable_by_key(|&(index, id)| {
            (
                id.map_or(11, |dst| numa::distance(src, dst)),
                core::cmp::Reverse(index),
            )
        });
        let local = sorted.iter().take_while(|r| r.1 == Some(src)).count();
        let indices: Vec<_> = sorted.iter().map(|r| r.0).collect();
        crate::serial_println!(
            "[numa] node {} local sections={} first={} GiB",
            src,
            local,
            indices.first().copied().unwrap_or(0)
        );
        orders.push(Order { indices, local });
    }
    let raw = Box::into_raw(Box::new(orders));
    if ORDERS
        .compare_exchange(
            core::ptr::null_mut(),
            raw,
            Ordering::Release,
            Ordering::Relaxed,
        )
        .is_err()
    {
        unsafe { drop(Box::from_raw(raw)) };
    }
}

#[inline]
fn take(index: usize, count: usize) -> Option<usize> {
    let z = zone(index)?;
    if z.available.load(Ordering::Relaxed) < count {
        return None;
    }
    let local = z.update(|b| {
        if count == 1 {
            b.alloc_frame()
        } else {
            b.alloc_contiguous(count)
        }
    })?;
    Some(index * FRAMES + local)
}

#[inline]
pub(super) fn allocate(count: usize) -> Option<usize> {
    // Orders are immutable and persist once published by the BSP.
    if let Some(orders) = unsafe { ORDERS.load(Ordering::Acquire).as_ref() } {
        let cpu = crate::arch::hal::cpu_id();
        return orders[numa::cpu_node(cpu)].allocate(cpu, count);
    }
    // UMA or early startup. Keep low memory for callers with constrained
    // addresses. Use high RAM first, including across 512 GiB boundaries.
    (0..LIMIT.load(Ordering::Relaxed))
        .rev()
        .find_map(|i| take(i, count))
}

/// For devices that form 32-bit addresses: only sections that end by 4 GiB.
pub(super) fn allocate_below_4g(count: usize) -> Option<usize> {
    let end = ((1usize << 32) / buddy::MAX_MEMORY).min(LIMIT.load(Ordering::Relaxed));
    (0..end).rev().find_map(|i| take(i, count))
}

impl Order {
    fn allocate(&self, cpu: usize, count: usize) -> Option<usize> {
        let (local, fallback) = self.indices.split_at(self.local);
        let split = if local.len() > 1 {
            cpu % local.len()
        } else {
            0
        };
        return local[split..]
            .iter()
            .chain(&local[..split])
            .chain(fallback)
            .find_map(|&i| take(i, count));
    }
}

/// A Wi-Fi adapter needs 8 MiB below 4 GiB, also on a computer whose memory
/// lies mostly above. Run with KUNIT_MEMORY=8192 to see the difference.
#[cfg(feature = "kunit")]
pub(crate) fn test_below_4g(ctx: &mut crate::kunit::TestContext) {
    const PAGES: usize = 2048;
    let before = free_frame_count();
    let give_back = |base: PhysAddr| {
        for i in 0..PAGES {
            free_frame(PhysAddr::new(base.as_u64() + (i * FRAME_SIZE) as u64));
        }
    };
    let found = [(); 2].map(|_| alloc_contiguous_below_4g(PAGES));
    for base in &found {
        let fits = base.as_ref().is_some_and(|b| b.as_u64() + (PAGES * FRAME_SIZE) as u64 <= 1 << 32);
        ctx.expect_true(fits, "8 MiB below 4 GiB");
    }
    found.into_iter().flatten().for_each(give_back);
    let any = alloc_contiguous_with(PAGES, FrameAllocPolicy::Any);
    let low = alloc_contiguous_with(PAGES, FrameAllocPolicy::LowIdentity);
    crate::serial_println!("[dma-test] any={:#x?} low={:#x?}", any.as_ref().map(|b| b.as_u64()), low.as_ref().map(|b| b.as_u64()));
    any.into_iter().chain(low).for_each(give_back);
    ctx.expect_eq(free_frame_count(), before, "all pages returned");
}

#[cfg(feature = "kunit")]
pub(crate) fn test_numa_locality(ctx: &mut crate::kunit::TestContext) {
    let Some(orders) = (unsafe { ORDERS.load(Ordering::Acquire).as_ref() }) else {
        ctx.expect_eq(numa::node_count(), 1, "UMA fallback");
        return;
    };
    let before = free_frame_count();
    for (node, order) in orders.iter().enumerate() {
        let Some(frame) = order.allocate(node, 1) else {
            ctx.expect_true(false, "cannot allocate test frame");
            continue;
        };
        let pa = frame_to_phys(frame);
        let target = numa::memory_node(pa.as_u64());
        crate::serial_println!(
            "[numa-test] source={} target={:?} page={:#x}",
            node,
            target,
            pa.as_u64()
        );
        if order.local > 0 {
            ctx.expect_eq(
                frame / FRAMES,
                order.indices[node % order.local],
                "per-CPU start arena",
            );
            if let Some(dst) = target {
                ctx.expect_eq(dst, node, "local arena preferred over remote");
            }
        }
        free_frame(pa);
    }
    ctx.expect_eq(free_frame_count(), before, "locality test returned pages");
}

/// Sample one page in every populated arena. Retain all patterns until
/// after all writes so aliases across PML4 or PDPT boundaries are visible.
#[cfg(feature = "kunit")]
pub(crate) fn test_sections(ctx: &mut crate::kunit::TestContext) {
    let count = LIMIT.load(Ordering::Acquire);
    let mut pages = Vec::with_capacity(count);
    let before = free_frame_count();
    for index in 0..count {
        let Some(frame) = take(index, 1) else {
            continue;
        };
        let pa = frame_to_phys(frame);
        let word = physmap::phys_to_virt(pa).unwrap().cast::<u64>();
        ctx.expect_eq(
            crate::memory::virtual_mem::virt_to_phys(crate::memory::address::VirtAddr::new(
                word as u64,
            )),
            Some(pa.as_u64()),
            "reverse lookup of direct mapping",
        );
        let tag = pa.as_u64() ^ 0x31c8_beef_9480_deda;
        unsafe {
            word.write_volatile(tag);
        }
        let refs = cow_slot(frame).unwrap();
        ctx.expect_eq(
            refs.load(Ordering::Relaxed),
            0,
            "private frame starts with no fork references",
        );
        refs.store((index % 249) as u8 + 1, Ordering::Relaxed);
        pages.push((pa, word, tag));
    }
    crate::serial_println!(
        "[phys-test] sections={} managed={} MiB highest page={:#x}",
        pages.len(),
        total_frames() / 256,
        pages.last().map_or(0, |p| p.0.as_u64())
    );
    ctx.expect_eq(
        free_frame_count() + pages.len(),
        before,
        "one frame charged per arena",
    );
    let mut batch = FrameRelease::new();
    for &(pa, word, tag) in &pages {
        let frame = pa.frame_index();
        let refs = cow_slot(frame).unwrap();
        ctx.expect_eq(
            refs.swap(0, Ordering::Relaxed),
            ((frame / FRAMES) % 249) as u8 + 1,
            "distinct CoW records",
        );
        ctx.expect_eq(
            unsafe { word.read_volatile() },
            tag,
            "high physical page aliases",
        );
        batch.push(pa);
    }
    drop(batch);
    ctx.expect_eq(
        free_frame_count(),
        before,
        "mixed arena releases accounted for",
    );
}
