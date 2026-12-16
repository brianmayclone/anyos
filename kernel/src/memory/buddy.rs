//! Buddy allocator for physical memory frames.
//!
//! Replaces the linear-scan bitmap allocator that has historically
//! sat behind `physical::alloc_frame` / `alloc_contiguous`. The
//! buddy algorithm gives us:
//!
//! * O(MAX_ORDER) worst-case allocation regardless of fragmentation.
//! * Automatic coalescing on free — adjacent buddies merge upward
//!   without an explicit defrag pass.
//! * Built-in support for large physically-contiguous requests (DMA
//!   buffers, GPU framebuffers).
//!
//! # Design
//!
//! Each physical zone owns its own fixed-size index and two bitmaps
//! (managed and used). The index records free blocks at every order.
//! Splitting and merging touch only these compact arrays, never the pages
//! themselves. This keeps cold or host-swapped pages out of the IRQ-off
//! critical section and prevents stale writes into free pages from changing
//! allocator links. No operation needs heap storage.
//!
//! Multi-frame `alloc_pages` allocations are aligned to a pair of frames.
//! One byte per pair records their order and rejects accidental partial
//! frees. `alloc_contiguous` and individual allocations are always freed
//! one frame at a time and need no updates to this table.

use crate::memory::FRAME_SIZE;

mod index;
use index::FreeIndex;

/// Capacity of one buddy arena. x86 indexes each GiB independently.
#[cfg(target_arch="x86_64")]
pub const MAX_MEMORY: usize = 1 << 30;
#[cfg(not(target_arch="x86_64"))]
pub const MAX_MEMORY: usize = 16 << 30;
pub const MAX_FRAMES: usize = MAX_MEMORY / FRAME_SIZE;
const BITMAP_BYTES: usize = MAX_FRAMES / 8;

/// Largest order the allocator can produce.
///
/// An order-o block spans 2^o frames. With 4 KiB pages the largest
/// contiguous allocation is 256 MiB.
pub const MAX_ORDER: usize = 16;
const NUM_ORDERS: usize = MAX_ORDER + 1;
/// Interior pair of a multi-frame allocation, never independently freeable.
const INTERIOR: u8 = u8::MAX;

/// Compute the smallest order whose block (2^order frames) holds at
/// least `n` frames.
///
/// `order_for(0)` is 0 (degenerate, callers reject n == 0).
/// `order_for(1)` is 0.
/// `order_for(2)` is 1.
/// `order_for(5)` is 3.
/// Saturates at MAX_ORDER for inputs > `1 << MAX_ORDER`.
#[inline]
pub const fn order_for(n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let bits = (usize::BITS - (n - 1).leading_zeros()) as usize;
    if bits > MAX_ORDER {
        MAX_ORDER
    } else {
        bits
    }
}

/// One zone of physical memory.
///
/// All state lives in statically-sized arrays (BSS), so this struct
/// can be embedded in a `Spinlock<BuddyZone>` static and used before
/// the heap allocator is up.
pub struct BuddyZone {
    /// Highest frame index ever exposed via `add_free_region`. Used
    /// to bound merge attempts: a buddy at or past `address_frames`
    /// is invalid and stops coalescing.
    pub address_frames: usize,
    /// Currently free frame count, summed over all orders. Maintained
    /// incrementally on alloc/free, never recomputed.
    pub free_frames: usize,
    /// Sum of frames added via `add_free_region` since init. Stays
    /// constant after init and is used by `physical::total_frames`.
    pub total_frames: usize,
    /// 1 bit per frame: `1` = currently allocated/reserved, `0` =
    /// free or never registered.
    used_bitmap: [u8; BITMAP_BYTES],
    /// 1 bit per frame: `1` = this zone owns/manages the frame.
    /// Needed because a zone may start at an arbitrary physical frame;
    /// unregistered gaps must not be treated as free RAM by audit or
    /// defensive free paths.
    managed_bitmap: [u8; BITMAP_BYTES],
    /// Zero for ordinary pages. Nonzero for a compound allocation
    /// (head order or INTERIOR), one byte per pair of frames.
    compound_order: [u8; MAX_FRAMES / 2],
    /// Keep the lowest block at each order inline. Splitting a large
    /// block then merging its buddies usually needs no index accesses.
    first: [u32; NUM_ORDERS],
    nonempty: u32,
    overflow: FreeIndex,
    /// Number of free blocks per order, for diagnostics and auditing.
    free_count: [u32; NUM_ORDERS],
}

impl BuddyZone {
    /// Construct an empty zone. Use `add_free_region` to populate it
    /// from E820 entries (or the ARM RAM extents), then `reserve_range`
    /// for the kernel image / BIOS / framebuffer / DMA pre-allocations.
    pub const fn new() -> Self {
        Self {
            address_frames: 0,
            free_frames: 0,
            total_frames: 0,
            used_bitmap: [0u8; BITMAP_BYTES],
            managed_bitmap: [0u8; BITMAP_BYTES],
            compound_order: [0; MAX_FRAMES / 2],
            first: [0; NUM_ORDERS],
            nonempty: 0,
            overflow: FreeIndex::new(),
            free_count: [0u32; NUM_ORDERS],
        }
    }

    // ── Bitmap ──────────────────────────────────────────────────────

    #[inline]
    fn mark_used_one(&mut self, frame: usize) {
        if frame >= MAX_FRAMES {
            return;
        }
        self.used_bitmap[frame >> 3] |= 1u8 << (frame & 7);
    }

    #[inline]
    fn mark_free_one(&mut self, frame: usize) {
        if frame >= MAX_FRAMES {
            return;
        }
        self.used_bitmap[frame >> 3] &= !(1u8 << (frame & 7));
    }

    /// Check the bitmap. Out-of-range frames are reported as used
    /// so callers (e.g. the deferred reaper walking corrupted PTEs)
    /// skip them rather than panic.
    #[inline]
    pub fn is_used(&self, frame: usize) -> bool {
        if frame >= MAX_FRAMES {
            return true;
        }
        self.used_bitmap[frame >> 3] & (1u8 << (frame & 7)) != 0
    }

    #[inline]
    fn mark_managed_one(&mut self, frame: usize) {
        if frame >= MAX_FRAMES {
            return;
        }
        self.managed_bitmap[frame >> 3] |= 1u8 << (frame & 7);
    }

    #[inline]
    fn is_managed(&self, frame: usize) -> bool {
        if frame >= MAX_FRAMES {
            return false;
        }
        self.managed_bitmap[frame >> 3] & (1u8 << (frame & 7)) != 0
    }

    fn mark_range_managed(&mut self, frame: usize, count: usize) {
        let end = frame + count;
        if end > MAX_FRAMES {
            return;
        }
        let mut f = frame;
        while f < end && (f & 7) != 0 {
            self.mark_managed_one(f);
            f += 1;
        }
        while f + 8 <= end {
            self.managed_bitmap[f >> 3] = 0xFF;
            f += 8;
        }
        while f < end {
            self.mark_managed_one(f);
            f += 1;
        }
    }

    /// Bulk mark a range used. Whole-byte writes when possible — the
    /// per-frame bit ops would otherwise dominate large block alloc
    /// (one alloc of 2^16 frames = 65536 separate bit ops).
    fn mark_range_used(&mut self, frame: usize, count: usize) {
        let end = frame + count;
        if end > MAX_FRAMES {
            return;
        }
        let mut f = frame;
        while f < end && (f & 7) != 0 {
            self.used_bitmap[f >> 3] |= 1u8 << (f & 7);
            f += 1;
        }
        while f + 8 <= end {
            self.used_bitmap[f >> 3] = 0xFF;
            f += 8;
        }
        while f < end {
            self.used_bitmap[f >> 3] |= 1u8 << (f & 7);
            f += 1;
        }
    }

    fn mark_range_free(&mut self, frame: usize, count: usize) {
        let end = frame + count;
        if end > MAX_FRAMES {
            return;
        }
        let mut f = frame;
        while f < end && (f & 7) != 0 {
            self.used_bitmap[f >> 3] &= !(1u8 << (f & 7));
            f += 1;
        }
        while f + 8 <= end {
            self.used_bitmap[f >> 3] = 0;
            f += 8;
        }
        while f < end {
            self.used_bitmap[f >> 3] &= !(1u8 << (f & 7));
            f += 1;
        }
    }

    // ── Free blocks ─────────────────────────────────────────────────

    /// A split or merge only changes block geometry. The caller updates
    /// the bitmap once for the exact range whose ownership changed.
    fn push_free(&mut self, frame: usize, order: usize) {
        if self.free_count[order] == 0 {
            self.first[order] = frame as u32;
            self.nonempty |= 1 << order;
        } else {
            let previous = self.first[order] as usize;
            self.first[order] = previous.min(frame) as u32;
            self.overflow.insert(previous.max(frame), order);
        }
        self.free_count[order] += 1;
        self.free_frames += 1 << order;
    }

    fn remove_specific(&mut self, frame: usize, order: usize) -> bool {
        let n = self.free_count[order];
        if n == 0 {
            return false;
        }
        if self.first[order] as usize == frame {
            if n == 1 {
                self.nonempty &= !(1 << order);
            } else {
                let next = self.overflow.first(order);
                if !self.overflow.remove(next, order) {
                    return false;
                }
                self.first[order] = next as u32;
            }
        } else if n == 1 || !self.overflow.remove(frame, order) {
            return false;
        }
        self.free_count[order] -= 1;
        self.free_frames -= 1 << order;
        true
    }

    // ── Initialisation ──────────────────────────────────────────────

    /// Add a usable region `[start, end)` of frames. Splits it into
    /// the largest power-of-two-aligned blocks that fit.
    pub fn add_free_region(&mut self, start_frame: usize, end_frame: usize) {
        if end_frame <= start_frame || end_frame > MAX_FRAMES {
            return;
        }
        if end_frame > self.address_frames {
            self.address_frames = end_frame;
        }
        self.total_frames += end_frame - start_frame;
        self.mark_range_managed(start_frame, end_frame - start_frame);
        self.mark_range_free(start_frame, end_frame - start_frame);
        let mut f = start_frame;
        while f < end_frame {
            let mut order = MAX_ORDER;
            loop {
                let size = 1usize << order;
                if (f & (size - 1)) == 0 && end_frame - f >= size {
                    break;
                }
                if order == 0 {
                    break;
                }
                order -= 1;
            }
            self.push_free(f, order);
            f += 1usize << order;
        }
    }

    /// Reserve a contiguous range of frames as already-allocated
    /// (kernel image, firmware tables, framebuffer ROM). Walks
    /// frame-by-frame; for each, locates the smallest free block
    /// that contains it, removes that block from its index,
    /// re-frees the other halves, and leaves the target frame
    /// marked used.
    pub fn reserve_range(&mut self, start_frame: usize, end_frame: usize) {
        for f in start_frame..end_frame.min(MAX_FRAMES) {
            self.reserve_frame(f);
        }
    }

    /// Reserve a single frame.
    pub fn reserve_frame(&mut self, frame: usize) {
        if frame >= MAX_FRAMES || !self.is_managed(frame) || self.is_used(frame) {
            return;
        }
        for o in 0..NUM_ORDERS {
            let head = frame & !((1usize << o) - 1);
            if !self.remove_specific(head, o) {
                continue;
            }
            // Split downward, freeing every half not containing `frame`.
            let mut block = head;
            let mut bo = o;
            while bo > 0 {
                bo -= 1;
                let half = 1usize << bo;
                let upper = block + half;
                if frame < upper {
                    self.push_free(upper, bo);
                } else {
                    self.push_free(block, bo);
                    block = upper;
                }
            }
            debug_assert_eq!(block, frame);
            self.mark_used_one(frame);
            return;
        }
        debug_assert!(false, "managed free frame missing from index");
    }

    // ── Allocation ──────────────────────────────────────────────────

    /// Allocate `2^want_order` contiguous frames. Returns the
    /// starting frame, or `None` on OOM.
    pub fn alloc_pages(&mut self, want_order: usize) -> Option<usize> {
        let frame = self.take_block(want_order)?;
        if want_order > 0 {
            let pair = frame >> 1;
            self.compound_order[pair] = want_order as u8;
            self.compound_order[pair + 1..pair + (1 << (want_order - 1))].fill(INTERIOR);
        }
        Some(frame)
    }

    fn take_block(&mut self, want_order: usize) -> Option<usize> {
        if want_order >= NUM_ORDERS {
            return None;
        }
        let available = self.nonempty & (u32::MAX << want_order);
        if available == 0 {
            return None;
        }
        let mut o = available.trailing_zeros() as usize;
        let frame = self.first[o] as usize;
        if !self.remove_specific(frame, o) {
            return None;
        }
        while o > want_order {
            o -= 1;
            let half = 1usize << o;
            let upper = frame + half;
            self.push_free(upper, o);
        }
        if want_order == 0 {
            self.mark_used_one(frame);
        } else {
            self.mark_range_used(frame, 1 << want_order);
        }
        Some(frame)
    }

    #[inline]
    pub fn alloc_frame(&mut self) -> Option<usize> {
        self.take_block(0)
    }

    /// Allocate exactly `count` physically-contiguous frames.
    ///
    /// Internally the buddy must grab a power-of-two block, but the public
    /// physical allocator has historically allowed callers to release a
    /// contiguous allocation one frame at a time via `free_frame()`. Preserve
    /// that contract by returning unused tail frames immediately and skipping
    /// compound allocation bookkeeping.
    pub fn alloc_contiguous(&mut self, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        if count > (1usize << MAX_ORDER) {
            return None;
        }
        let order = order_for(count);
        let block_count = 1usize << order;
        let frame = self.take_block(order)?;
        // Return the unused suffix as aligned buddy blocks. Its left
        // neighbour is allocated, so none can merge. Freeing each frame
        // individually used to split/merge thousands of times under the
        // zone spinlock (with interrupts disabled).
        let mut offset = count;
        if count < block_count {
            self.mark_range_free(frame + count, block_count - count);
        }
        while offset < block_count {
            let tail_order = offset.trailing_zeros() as usize;
            self.push_free(frame + offset, tail_order);
            offset += 1 << tail_order;
        }

        Some(frame)
    }

    // ── Free ────────────────────────────────────────────────────────

    /// Free a block of `order` previously returned by `alloc_pages(order)`.
    /// Coalesces upward as far as both buddies remain free at the
    /// same order.
    pub fn free_pages(&mut self, frame: usize, order: usize) {
        if order >= NUM_ORDERS || frame >= MAX_FRAMES {
            return;
        }
        let count = 1usize << order;
        if frame & (count - 1) != 0
            || !self.is_managed(frame)
            || !self.is_used(frame)
            || self.compound_order[frame >> 1] as usize != order
        {
            // Reject double frees, partial frees and wrong orders before
            // changing the index. A valid compound head owns the whole run.
            return;
        }
        if order > 0 {
            self.compound_order[frame >> 1..(frame + count) >> 1].fill(0);
        }

        let mut block = frame;
        let mut bo = order;
        while bo < MAX_ORDER {
            let buddy = block ^ (1usize << bo);
            if buddy + (1usize << bo) > self.address_frames {
                break;
            }
            if !self.remove_specific(buddy, bo) {
                break;
            }
            if buddy < block {
                block = buddy;
            }
            bo += 1;
        }
        if order == 0 {
            self.mark_free_one(frame);
        } else {
            self.mark_range_free(frame, count);
        }
        self.push_free(block, bo);
    }

    /// A compound allocation can also be released by its head frame.
    pub fn free_frame(&mut self, frame: usize) {
        if frame < MAX_FRAMES {
            self.free_pages(frame, self.compound_order[frame >> 1] as usize);
        }
    }

    // ── Diagnostics ─────────────────────────────────────────────────

    /// Compare the index with its summaries, per-order counters and both
    /// ownership bitmaps. Called by tests, never on the hot path.
    pub fn audit(&self) -> Result<(), &'static str> {
        let mut total_free_frames = 0usize;
        for o in 0..NUM_ORDERS {
            let block_size = 1usize << o;
            let check = |frame: usize| {
                if frame + block_size > self.address_frames {
                    return Err("free block extends past end of memory");
                }
                if (frame..frame + block_size).any(|f| !self.is_managed(f) || self.is_used(f)) {
                    return Err("free block overlaps a hole or an allocated frame");
                }
                Ok(())
            };
            let first = self.first[o] as usize;
            let visible = self.nonempty & (1 << o) != 0;
            if visible {
                if first & (block_size - 1) != 0 {
                    return Err("misaligned free block");
                }
                check(first)?;
            }
            let count = self.overflow.audit_order(o, |frame| {
                if !visible || first >= frame {
                    return Err("incorrect first free block");
                }
                check(frame)
            })? + visible as u32;
            if count != self.free_count[o] {
                return Err("free_count[order] disagrees with index");
            }
            total_free_frames += (count as usize) * block_size;
        }
        if total_free_frames != self.free_frames {
            return Err("sum of free block sizes != free_frames");
        }
        let bitmap_free_frames = (0..self.address_frames)
            .filter(|&frame| self.is_managed(frame) && !self.is_used(frame))
            .count();
        if bitmap_free_frames != self.free_frames {
            return Err("bitmap free count != free_frames");
        }
        Ok(())
    }

    /// Return per-order free-block counts. For diagnostic dumps.
    pub fn free_counts(&self) -> [u32; NUM_ORDERS] {
        self.free_count
    }
}
