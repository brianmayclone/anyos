//! User-space heap allocator with free-list, coalescing, and mmap fallback.
//!
//! Small allocations use `sbrk()` with a sorted linked-list free list (via
//! libheap).  When the sbrk region is exhausted, the allocator transparently
//! falls back to `mmap()` which draws from a separate 1.25 GiB virtual region
//! (0x70000000–0xBF000000).
//!
//! Large allocations (≥ MMAP_THRESHOLD) go directly through `mmap()` so they
//! can be returned to the OS on dealloc via `munmap()` without fragmenting
//! the sbrk heap.
//!
//! The `GlobalAlloc` trait provides the `Layout` on dealloc, so no per-block
//! header is needed — the block size is recomputed from the layout.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use libheap::{block_size, free_list_alloc_aligned, free_list_dealloc, BreakArena, FreeBlock};

#[global_allocator]
static ALLOCATOR: FreeListAlloc = FreeListAlloc;

struct FreeListAlloc;

/// Spinlock protecting all heap state (sbrk + free list).
static HEAP_LOCK: AtomicBool = AtomicBool::new(false);

// ── Size-class bucket cache for O(1) small allocations ──────────────
// LIFO stacks for common allocation sizes. Bypasses the free-list
// entirely for exact-match sizes, eliminating lock contention.

const NUM_BUCKETS: usize = 6;
const BUCKET_SIZES: [usize; NUM_BUCKETS] = [32, 64, 128, 256, 512, 1024];
const BUCKET_MAX: usize = 64; // max blocks per bucket

#[repr(C)]
struct BucketNode {
    next: *mut BucketNode,
}

struct Bucket {
    head: *mut BucketNode,
    count: usize,
}

static mut BUCKETS: [Bucket; NUM_BUCKETS] = [
    Bucket {
        head: ptr::null_mut(),
        count: 0,
    },
    Bucket {
        head: ptr::null_mut(),
        count: 0,
    },
    Bucket {
        head: ptr::null_mut(),
        count: 0,
    },
    Bucket {
        head: ptr::null_mut(),
        count: 0,
    },
    Bucket {
        head: ptr::null_mut(),
        count: 0,
    },
    Bucket {
        head: ptr::null_mut(),
        count: 0,
    },
];

/// Map exact size to bucket index (only exact matches).
#[inline]
fn bucket_index(size: usize) -> Option<usize> {
    match size {
        32 => Some(0),
        64 => Some(1),
        128 => Some(2),
        256 => Some(3),
        512 => Some(4),
        1024 => Some(5),
        _ => None,
    }
}

/// Reserved bytes local to this allocator, protected by HEAP_LOCK.
static mut ARENA: BreakArena = BreakArena::new();

/// Head of the sorted free list.
static mut FREE_LIST: *mut FreeBlock = ptr::null_mut();

/// Allocations ≥ this size bypass sbrk and go directly through mmap/munmap.
/// 64 KiB — matches typical OS large-allocation thresholds.
const MMAP_THRESHOLD: usize = 64 * 1024;
/// Start of the mmap virtual address region.
///
/// SYS_MMAP now uses the kernel's high-VA allocator (above 4 GiB) so the
/// returned pointers all live in the upper canonical-low half. The lower
/// bound below is the kernel's MMAP64_BASE constant.
const MMAP_REGION_START: u64 = 0x0000_0001_0000_0000;
/// End of the mmap virtual address region (kernel MMAP64_LIMIT).
const MMAP_REGION_END: u64 = 0x0000_4000_0000_0000;

/// The first allocation reserves its own arena. Keep the entry-point hook
/// without sampling a shared program break that can immediately change.
pub fn init() {}

#[inline]
fn lock() {
    let mut spins = 0u32;
    while HEAP_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
        spins = spins.saturating_add(1);
        // Userspace must not monopolize all CPUs while waiting for the heap
        // lock. Under allocation-heavy multi-threaded loads the lock holder can
        // otherwise be descheduled while every other runnable thread just burns
        // cycles here, making the process look deadlocked.
        if spins >= 1024 {
            spins = 0;
            crate::process::yield_cpu();
        }
    }
}

#[inline]
fn unlock() {
    HEAP_LOCK.store(false, Ordering::Release);
}

/// Round `size` up to the next page boundary (4 KiB).
#[inline]
fn page_align(size: usize) -> usize {
    (size + 4095) & !4095
}

/// Allocate via `mmap()`.  Returns null on failure.
///
/// The kernel returns zeroed, page-aligned memory from the mmap region.
#[inline]
fn mmap_alloc(size: usize) -> *mut u8 {
    let mapped_size = page_align(size);
    let ptr = crate::process::mmap(mapped_size);
    if ptr.is_null() {
        return ptr::null_mut();
    }
    // Verify the returned address is within the mmap region.
    let addr = ptr as u64;
    if addr < MMAP_REGION_START || addr >= MMAP_REGION_END {
        // Unexpected — free it and fall through.
        crate::process::munmap(ptr, mapped_size);
        return ptr::null_mut();
    }
    ptr
}

/// Check whether a pointer falls into the mmap region.
#[inline]
fn is_mmap_ptr(ptr: *mut u8) -> bool {
    let addr = ptr as u64;
    addr >= MMAP_REGION_START && addr < MMAP_REGION_END
}

unsafe impl GlobalAlloc for FreeListAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = block_size(layout);

        // Large allocations go directly through mmap (no free-list overhead,
        // and the pages are returned to the OS on dealloc).
        if size >= MMAP_THRESHOLD {
            return mmap_alloc(size);
        }

        // Size-class buckets guarantee the default 16-byte alignment.
        if let Some(bi) = bucket_index(size).filter(|_| layout.align() <= 16) {
            lock();
            let bucket = &mut BUCKETS[bi];
            if !bucket.head.is_null() {
                let node = bucket.head;
                bucket.head = (*node).next;
                bucket.count -= 1;
                unlock();
                return node as *mut u8;
            }
            unlock();
        }

        lock();

        // 1) Search free list for first fit.
        let ptr = free_list_alloc_aligned(&raw mut FREE_LIST, size, layout.align());
        if !ptr.is_null() {
            unlock();
            return ptr;
        }

        let ptr = (&mut *(&raw mut ARENA)).allocate(&raw mut FREE_LIST, layout, |bytes| {
            crate::process::sbrk(bytes as i32) as u64
        });
        unlock();
        if ptr.is_null() { mmap_alloc(size) } else { ptr }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() {
            return;
        }

        let size = block_size(layout);
        // Large allocations from mmap are returned directly to the OS.
        if is_mmap_ptr(ptr) {
            let mapped_size = page_align(size);
            crate::process::munmap(ptr, mapped_size);
            return;
        }

        // Ultra-fast path: return to size-class bucket (O(1))
        if let Some(bi) = bucket_index(size).filter(|_| layout.align() <= 16) {
            lock();
            let bucket = &mut BUCKETS[bi];
            if bucket.count < BUCKET_MAX {
                let node = ptr as *mut BucketNode;
                (*node).next = bucket.head;
                bucket.head = node;
                bucket.count += 1;
                unlock();
                return;
            }
            unlock();
        }

        // Small sbrk allocations go back to the free list.
        lock();
        free_list_dealloc(&raw mut FREE_LIST, ptr, size);
        unlock();
    }
}
