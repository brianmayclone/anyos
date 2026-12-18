//! Shared free-list heap primitives for anyOS user-space allocators.
//!
//! Provides the core free-list search (first-fit with splitting) and
//! dealloc (sorted insert with coalescing) logic used by all user-space
//! allocators: stdlib (custom impl with mmap fallback) and all DLLs
//! (via the [`dll_allocator!`] macro).
//!
//! # DLL Allocator Macro
//!
//! DLLs should use the [`dll_allocator!`] macro to define their
//! `#[global_allocator]`. It generates a free-list allocator with mmap
//! fallback. The syscall module must export:
//! - `sbrk(u32) -> u64` (returns `u64::MAX` or `u32::MAX as u64` on failure)
//! - `mmap(u32) -> u64` (returns `u64::MAX` or `u32::MAX as u64` on failure)
//! - `munmap(u64, u32) -> u64` (returns 0 on success)
//!
//! ```ignore
//! libheap::dll_allocator!(crate::syscall::sbrk, crate::syscall::mmap, crate::syscall::munmap);
//! ```

#![cfg_attr(not(feature = "host"), no_std)]

use core::alloc::Layout;
use core::ptr;

/// Free block node — stored in-place in freed memory.
/// Blocks are sorted by address to enable coalescing.
#[repr(C)]
pub struct FreeBlock {
    pub size: usize,
    pub next: *mut FreeBlock,
}

/// Minimum block size (must fit a FreeBlock node = 16 bytes on 64-bit).
pub const MIN_BLOCK: usize = 16;

/// Some anyOS syscall veneers return 32-bit `u32::MAX` widened to `u64`
/// instead of `u64::MAX`. Treat both as failure sentinels.
#[inline]
pub fn is_syscall_error_u64(value: u64) -> bool {
    value == u64::MAX || value == u32::MAX as u64
}

/// Round `value` up to the next multiple of `align`.
#[inline]
pub fn align_up(value: usize, align: usize) -> usize {
    (value + align - 1) & !(align - 1)
}

/// Compute the actual block size for a layout (same formula for alloc and dealloc).
#[inline]
pub fn block_size(layout: Layout) -> usize {
    align_up(layout.size().max(MIN_BLOCK), layout.align().max(16))
}

/// One allocator's unconsumed portion of its last program-break reservation.
/// Other DLLs and the executable have independent locks and independent tails.
pub struct BreakArena {
    next: usize,
    end: usize,
}

impl BreakArena {
    pub const fn new() -> Self {
        Self { next: 0, end: 0 }
    }

    /// Bump within our own tail, or reserve enough space in one positive
    /// sbrk call even when another allocator has moved the break. Only the
    /// returned address establishes ownership, never an earlier sbrk(0).
    ///
    /// # Safety
    /// Caller must exclusively own this arena and the free list. A successful
    /// grow must grant exclusive use of the requested bytes starting at the
    /// returned address. Existing grants must remain valid.
    #[inline]
    pub unsafe fn allocate(
        &mut self,
        free_list: *mut *mut FreeBlock,
        layout: Layout,
        grow: impl FnOnce(u32) -> u64,
    ) -> *mut u8 {
        let size = block_size(layout);
        let align = layout.align().max(MIN_BLOCK);
        let mut start = self.next;
        if self.end.saturating_sub(align_up(start, align)) < size {
            // A foreign reservation may leave us with an arbitrarily aligned
            // base. Never rely on getting an adjacent second grant.
            let Some(bytes) = size.checked_add(align - 1).and_then(|n| n.checked_add(4095)) else {
                return ptr::null_mut();
            };
            let bytes = bytes & !4095;
            if bytes > i32::MAX as usize {
                return ptr::null_mut();
            }
            let base = grow(bytes as u32);
            if base == 0 || is_syscall_error_u64(base) || base > usize::MAX as u64 {
                return ptr::null_mut();
            }
            let base = base as usize;
            let Some(end) = base.checked_add(bytes) else { return ptr::null_mut() };
            if base < self.end || end > isize::MAX as usize {
                return ptr::null_mut();
            }
            if base != self.end {
                // Return only our old tail, never the gap occupied by a DLL.
                self.recycle_until(free_list, self.end);
                start = base;
                self.next = base;
            }
            self.end = end;
        }
        let aligned = align_up(start, align);
        if aligned != start {
            self.recycle_until(free_list, aligned);
        }
        self.next = aligned + size;
        aligned as *mut u8
    }

    #[inline]
    unsafe fn recycle_until(&self, list: *mut *mut FreeBlock, end: usize) {
        let start = align_up(self.next, MIN_BLOCK);
        let size = end.saturating_sub(start) & !(MIN_BLOCK - 1);
        if size >= MIN_BLOCK {
            free_list_dealloc(list, start as *mut u8, size);
        }
    }
}

/// Search the free list for a first-fit block of at least `size` bytes.
///
/// If a suitable block is found, it is removed from the free list (with optional
/// splitting if the remainder is large enough) and returned as a pointer.
/// Returns null if no suitable block exists.
///
/// # Safety
/// `free_list` must point to a valid free list head pointer.
#[inline]
pub unsafe fn free_list_alloc(free_list: *mut *mut FreeBlock, size: usize) -> *mut u8 {
    free_list_alloc_aligned(free_list, size, 1)
}

/// First-fit search that also checks the requested layout alignment.
///
/// # Safety
/// Same requirements as `free_list_alloc`. Alignment must be a power of two.
#[inline]
pub unsafe fn free_list_alloc_aligned(
    free_list: *mut *mut FreeBlock,
    size: usize,
    align: usize,
) -> *mut u8 {
    let mut prev: *mut FreeBlock = ptr::null_mut();
    let mut curr = *free_list;
    while !curr.is_null() {
        if (*curr).size >= size && (curr as usize) & (align - 1) == 0 {
            let remaining = (*curr).size - size;
            // Deallocation only returns the rounded request size. Dropping
            // a minimum-size tail here would leave a permanent gap.
            if remaining >= MIN_BLOCK {
                // Split: allocate from front, new free block after
                let new_free = (curr as *mut u8).add(size) as *mut FreeBlock;
                (*new_free).size = remaining;
                (*new_free).next = (*curr).next;
                if prev.is_null() {
                    *free_list = new_free;
                } else {
                    (*prev).next = new_free;
                }
            } else {
                // Use entire block
                if prev.is_null() {
                    *free_list = (*curr).next;
                } else {
                    (*prev).next = (*curr).next;
                }
            }
            return curr as *mut u8;
        }
        prev = curr;
        curr = (*curr).next;
    }
    ptr::null_mut()
}

/// Insert a freed block into the sorted free list with coalescing.
///
/// The block is inserted at its address-sorted position. Adjacent blocks
/// are merged (coalesced) to reduce fragmentation.
///
/// # Safety
/// `free_list` must point to a valid free list head pointer.
/// `ptr` must point to a previously allocated block of `size` bytes.
#[inline]
pub unsafe fn free_list_dealloc(free_list: *mut *mut FreeBlock, ptr: *mut u8, size: usize) {
    if ptr.is_null() {
        return;
    }

    let block = ptr as *mut FreeBlock;
    (*block).size = size;

    // Insert sorted by address for coalescing
    let mut prev: *mut FreeBlock = ptr::null_mut();
    let mut curr = *free_list;
    while !curr.is_null() && (curr as usize) < (block as usize) {
        prev = curr;
        curr = (*curr).next;
    }

    (*block).next = curr;
    if prev.is_null() {
        *free_list = block;
    } else {
        (*prev).next = block;
    }

    // Coalesce with next
    if !curr.is_null() && (block as *mut u8).add((*block).size) == curr as *mut u8 {
        (*block).size += (*curr).size;
        (*block).next = (*curr).next;
    }
    // Coalesce with prev
    if !prev.is_null() && (prev as *mut u8).add((*prev).size) == block as *mut u8 {
        (*prev).size += (*block).size;
        (*prev).next = (*block).next;
    }
}

/// Define a `#[global_allocator]` for a DLL with sbrk + mmap fallback.
///
/// Generates a private module with a `DllFreeListAlloc` struct implementing
/// `GlobalAlloc`. Small allocations use sbrk with a free list; large
/// allocations (>= 64 KiB) go directly through mmap. When sbrk fails,
/// any allocation transparently falls back to mmap.
///
/// # Arguments
///
/// - `$sbrk` — `fn(u32) -> u64`, returns `u64::MAX` or `u32::MAX as u64` on failure
/// - `$mmap` — `fn(u32) -> u64`, returns `u64::MAX` or `u32::MAX as u64` on failure
/// - `$munmap` — `fn(u64, u32) -> u64`, returns 0 on success
///
/// # Example
///
/// ```ignore
/// libheap::dll_allocator!(crate::syscall::sbrk, crate::syscall::mmap, crate::syscall::munmap);
/// ```
/// On host: dll_allocator! is a no-op (system allocator handles everything).
#[cfg(feature = "host")]
#[macro_export]
macro_rules! dll_allocator {
    ($sbrk:path, $mmap:path, $munmap:path) => {};
}

#[cfg(not(feature = "host"))]
#[macro_export]
macro_rules! dll_allocator {
    ($sbrk:path, $mmap:path, $munmap:path) => {
        mod _dll_heap {
            use core::alloc::{GlobalAlloc, Layout};
            use core::ptr;
            use core::sync::atomic::{AtomicBool, Ordering};

            struct DllFreeListAlloc;

            static mut FREE_LIST: *mut $crate::FreeBlock = ptr::null_mut();
            static mut ARENA: $crate::BreakArena = $crate::BreakArena::new();
            static HEAP_LOCK: AtomicBool = AtomicBool::new(false);

            /// Allocations >= this size bypass sbrk and go directly through mmap.
            const MMAP_THRESHOLD: usize = 64 * 1024;

            /// Start of the mmap virtual address region.
            ///
            /// SYS_MMAP now returns full 64-bit addresses from the high mmap
            /// region. DLL allocators must accept the same range as stdlib,
            /// otherwise large DLL-local allocations are treated as failures.
            const MMAP_REGION_START: u64 = 0x0000_0001_0000_0000;
            /// End of the mmap virtual address region.
            const MMAP_REGION_END: u64 = 0x0000_4000_0000_0000;

            /// Round `size` up to the next page boundary (4 KiB).
            #[inline]
            fn page_align(size: usize) -> usize {
                (size + 4095) & !4095
            }

            /// Check whether a pointer falls into the mmap region.
            #[inline]
            fn is_mmap_ptr(ptr: *mut u8) -> bool {
                let addr = ptr as u64;
                addr >= MMAP_REGION_START && addr < MMAP_REGION_END
            }

            /// Allocate via mmap. Returns null on failure.
            #[inline]
            fn mmap_alloc(size: usize) -> *mut u8 {
                let mapped_size = page_align(size) as u32;
                let mmap_fn: fn(u32) -> u64 = $mmap;
                let addr = mmap_fn(mapped_size);
                if $crate::is_syscall_error_u64(addr) {
                    return ptr::null_mut();
                }
                if addr < MMAP_REGION_START || addr >= MMAP_REGION_END {
                    let munmap_fn: fn(u64, u32) -> u64 = $munmap;
                    munmap_fn(addr, mapped_size);
                    return ptr::null_mut();
                }
                addr as *mut u8
            }

            #[inline]
            fn lock() {
                while HEAP_LOCK
                    .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                    .is_err()
                {
                    core::hint::spin_loop();
                }
            }

            #[inline]
            fn unlock() {
                HEAP_LOCK.store(false, Ordering::Release);
            }

            unsafe impl GlobalAlloc for DllFreeListAlloc {
                unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
                    let size = $crate::block_size(layout);

                    // Large allocations go directly through mmap.
                    if size >= MMAP_THRESHOLD {
                        return mmap_alloc(size);
                    }

                    lock();

                    // 1) Search free list for first fit.
                    let ptr = $crate::free_list_alloc_aligned(&raw mut FREE_LIST, size, layout.align());
                    if !ptr.is_null() {
                        unlock();
                        return ptr;
                    }

                    let ptr = (&mut *(&raw mut ARENA)).allocate(&raw mut FREE_LIST, layout, $sbrk);
                    unlock();
                    if ptr.is_null() { mmap_alloc(size) } else { ptr }
                }

                unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
                    if ptr.is_null() {
                        return;
                    }

                    let size = $crate::block_size(layout);

                    // mmap allocations are returned directly to the OS.
                    if is_mmap_ptr(ptr) {
                        let mapped_size = page_align(size) as u32;
                        let munmap_fn: fn(u64, u32) -> u64 = $munmap;
                        munmap_fn(ptr as u64, mapped_size);
                        return;
                    }

                    // sbrk allocations go back to the free list.
                    lock();
                    $crate::free_list_dealloc(&raw mut FREE_LIST, ptr, size);
                    unlock();
                }
            }

            #[global_allocator]
            static ALLOCATOR: DllFreeListAlloc = DllFreeListAlloc;
        }
    };
}
