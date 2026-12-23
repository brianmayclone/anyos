//! Size-segregated allocator for mmap-backed applications.
//!
//! Each aligned slab contains only one size class. Its header and recycled
//! slots are intrusive, so dropping a large DOM never needs to allocate or
//! walk unrelated free blocks. Lists are protected per size class. Mapping
//! and releasing pages take place outside the critical sections.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ptr::{self, null_mut};
use core::sync::atomic::{AtomicBool, Ordering};

const PAGE: usize = 4096;
const SLAB: usize = 64 * 1024;
const MAX_SLOT: usize = SLAB / 4;
const CLASSES: usize = 36;

#[repr(C)]
struct Slab {
    prev: *mut Slab,
    next: *mut Slab,
    recycled: *mut u8,
    cursor: usize,
    live: usize,
}

struct List {
    partial: *mut Slab,
    // At most one cached empty slab per class. Prefer filling partial slabs.
    spare: *mut Slab,
}

struct Class {
    locked: AtomicBool,
    list: UnsafeCell<List>,
}

// All accesses to the list and the slabs it owns use the same class lock.
unsafe impl Sync for Class {}

impl Class {
    const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
            list: UnsafeCell::new(List {
                partial: null_mut(),
                spare: null_mut(),
            }),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut List) -> R) -> R {
        lock(&self.locked);
        let result = f(unsafe { &mut *self.list.get() });
        self.locked.store(false, Ordering::Release);
        result
    }
}

/// Mapped memory that is not in use. Asking the kernel for pages costs a
/// system call, a fault per page and, on release, a TLB flush on every CPU
/// that runs a thread of the program. Both stores are small and bounded.
struct Reserve {
    locked: AtomicBool,
    stock: UnsafeCell<Stock>,
}

struct Stock {
    slabs: [*mut u8; SPARE_SLABS],
    slab_count: usize,
    extents: [(*mut u8, usize); SPARE_EXTENTS],
    extent_count: usize,
    extent_bytes: usize,
}

const SPARE_SLABS: usize = 64;
/// Slabs mapped at once.
const SLAB_BATCH: usize = 8;
const SPARE_EXTENTS: usize = 64;
const MAX_EXTENT: usize = 1024 * 1024;
const SPARE_BYTES: usize = 8 * 1024 * 1024;

// The lock guards the stock. The memory in it belongs to nobody else.
unsafe impl Sync for Reserve {}

static RESERVE: Reserve = Reserve {
    locked: AtomicBool::new(false),
    stock: UnsafeCell::new(Stock {
        slabs: [null_mut(); SPARE_SLABS],
        slab_count: 0,
        extents: [(null_mut(), 0); SPARE_EXTENTS],
        extent_count: 0,
        extent_bytes: 0,
    }),
};

impl Reserve {
    fn with<R>(&self, f: impl FnOnce(&mut Stock) -> R) -> R {
        lock(&self.locked);
        let result = f(unsafe { &mut *self.stock.get() });
        self.locked.store(false, Ordering::Release);
        result
    }

    unsafe fn take_slab(&self) -> *mut u8 {
        let slab = self.with(|stock| stock.take_slab());
        if !slab.is_null() {
            return slab;
        }
        let batch = map_aligned(SLAB * SLAB_BATCH, SLAB);
        if batch.is_null() {
            return map_aligned(SLAB, SLAB);
        }
        for index in 1..SLAB_BATCH {
            self.put_slab(batch.add(index * SLAB));
        }
        batch
    }

    unsafe fn put_slab(&self, slab: *mut u8) {
        let kept = self.with(|stock| {
            let free = stock.slab_count < SPARE_SLABS;
            if free {
                stock.slabs[stock.slab_count] = slab;
                stock.slab_count += 1;
            }
            free
        });
        if !kept {
            crate::process::munmap(slab, SLAB);
        }
    }

    unsafe fn take_extent(&self, len: usize) -> *mut u8 {
        self.with(|stock| stock.take_extent(len))
    }

    unsafe fn put_extent(&self, extent: *mut u8, len: usize) {
        let kept = len <= MAX_EXTENT && self.with(|stock| {
            let free = stock.extent_count < SPARE_EXTENTS && stock.extent_bytes + len <= SPARE_BYTES;
            if free {
                stock.extents[stock.extent_count] = (extent, len);
                stock.extent_count += 1;
                stock.extent_bytes += len;
            }
            free
        });
        if !kept {
            crate::process::munmap(extent, len);
        }
    }
}

impl Stock {
    fn take_slab(&mut self) -> *mut u8 {
        if self.slab_count == 0 {
            return null_mut();
        }
        self.slab_count -= 1;
        self.slabs[self.slab_count]
    }

    /// The most recently released extent of exactly this length.
    fn take_extent(&mut self, len: usize) -> *mut u8 {
        let Some(index) = self.extents[..self.extent_count].iter().rposition(|e| e.1 == len) else {
            return null_mut();
        };
        let extent = self.extents[index].0;
        self.extent_count -= 1;
        self.extents[index] = self.extents[self.extent_count];
        self.extent_bytes -= len;
        extent
    }
}

/// The mapped length of a block without a slot. Eight steps per doubling
/// let blocks of similar size reuse each other's pages.
#[inline]
fn extent(size: usize) -> usize {
    let step = if size <= MAX_EXTENT { (size.next_power_of_two() / 16).max(PAGE) } else { PAGE };
    size.max(1).next_multiple_of(step)
}

fn lock(locked: &AtomicBool) {
    let mut spins = 0u32;
    while locked.load(Ordering::Relaxed)
        || locked.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err()
    {
        core::hint::spin_loop();
        spins += 1;
        if spins == 1024 {
            spins = 0;
            crate::process::yield_cpu();
        }
    }
}

static BINS: [Class; CLASSES] = [const { Class::new() }; CLASSES];

/// Exact 16-byte multiples up to 128, then four classes per doubling.
/// Every slot starts at a multiple of its size, satisfying Layout::align().
#[inline]
fn slot(layout: Layout) -> Option<(usize, usize)> {
    let n = layout.size().max(layout.align()).max(1);
    if n > MAX_SLOT {
        return None;
    }
    // Both the class step and alignment are powers of two. Use masks
    // and shifts here since this runs on every allocation and free.
    let shift = if n <= 128 {
        4
    } else {
        n.next_power_of_two().trailing_zeros() - 3
    };
    let mask = (1usize << shift).max(layout.align()) - 1;
    let size = (n + mask) & !mask;
    let index = 4 * (shift as usize - 4) + (size >> shift) - 1;
    Some((index, size))
}

/// Map a page-aligned extent with optional stricter alignment. Returning the
/// two unused page ranges keeps unmap independent of pointer-side metadata.
unsafe fn map_aligned(len: usize, align: usize) -> *mut u8 {
    let extra = align.saturating_sub(PAGE);
    let Some(total) = len.checked_add(extra).filter(|&n| n <= isize::MAX as usize) else {
        return null_mut();
    };
    let base = crate::process::mmap(total);
    if base.is_null() || extra == 0 {
        return base;
    }
    let prefix = (base as usize).wrapping_neg() & (align - 1);
    let aligned = base.add(prefix);
    if prefix != 0 {
        crate::process::munmap(base, prefix);
    }
    if extra > prefix {
        crate::process::munmap(aligned.add(len), extra - prefix);
    }
    aligned
}

impl List {
    unsafe fn push(&mut self, slab: *mut Slab) {
        (*slab).prev = null_mut();
        (*slab).next = self.partial;
        if !self.partial.is_null() {
            (*self.partial).prev = slab;
        }
        self.partial = slab;
    }

    unsafe fn unlink(&mut self, slab: *mut Slab) {
        let prev = (*slab).prev;
        let next = (*slab).next;
        if prev.is_null() {
            self.partial = next;
        } else {
            (*prev).next = next;
        }
        if !next.is_null() {
            (*next).prev = prev;
        }
    }

    unsafe fn take(&mut self, size: usize) -> *mut u8 {
        if self.partial.is_null() {
            if self.spare.is_null() {
                return null_mut();
            }
            self.push(self.spare);
            self.spare = null_mut();
        }
        let slab = self.partial;
        let mut out = (*slab).recycled;
        if out.is_null() {
            out = slab.cast::<u8>().add((*slab).cursor);
            (*slab).cursor += size;
        } else {
            (*slab).recycled = out.cast::<*mut u8>().read();
        }
        (*slab).live += 1;
        if (*slab).recycled.is_null() && (*slab).cursor + size > SLAB {
            self.unlink(slab);
        }
        out
    }

    unsafe fn put(&mut self, block: *mut u8, size: usize) -> *mut Slab {
        let slab = block.map_addr(|p| p & !(SLAB - 1)).cast::<Slab>();
        if (*slab).recycled.is_null() && (*slab).cursor + size > SLAB {
            self.push(slab);
        }
        block.cast::<*mut u8>().write((*slab).recycled);
        (*slab).recycled = block;
        (*slab).live -= 1;
        if (*slab).live == 0 {
            self.unlink(slab);
            if !self.spare.is_null() {
                return slab;
            }
            self.spare = slab;
        }
        null_mut()
    }
}

pub struct MmapHeap;

#[cfg_attr(not(test), global_allocator)]
static ALLOCATOR: MmapHeap = MmapHeap;

/// The statically initialized bins need no program break.
pub fn init() {}

unsafe impl GlobalAlloc for MmapHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some((index, size)) = slot(layout) else {
            let len = extent(layout.size());
            if layout.align() <= PAGE && len <= MAX_EXTENT {
                let ptr = RESERVE.take_extent(len);
                if !ptr.is_null() {
                    return ptr;
                }
            }
            return map_aligned(len, layout.align());
        };
        let bin = &BINS[index];
        let ptr = bin.with(|list| list.take(size));
        if !ptr.is_null() {
            return ptr;
        }
        let slab = RESERVE.take_slab().cast::<Slab>();
        if slab.is_null() {
            // Another thread may have freed a slot while mmap was running.
            return bin.with(|list| list.take(size));
        }
        ptr::write(
            slab,
            Slab {
                prev: null_mut(),
                next: null_mut(),
                recycled: null_mut(),
                cursor: core::mem::size_of::<Slab>().next_multiple_of(size),
                live: 0,
            },
        );
        bin.with(|list| {
            list.push(slab);
            list.take(size)
        })
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let Ok(next) = Layout::from_size_align(new_size, layout.align()) else {
            return null_mut();
        };
        // Releasing either layout must select the same slab class or the
        // same direct mapping. In that case the allocation already fits.
        let same = match (slot(layout), slot(next)) {
            (Some(old), Some(new)) => old == new,
            (None, None) => extent(layout.size()) == extent(new_size),
            _ => false,
        };
        if same {
            return ptr;
        }
        let out = self.alloc(next);
        if !out.is_null() {
            ptr::copy_nonoverlapping(ptr, out, layout.size().min(new_size));
            self.dealloc(ptr, layout);
        }
        out
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let Some((index, size)) = slot(layout) else {
            RESERVE.put_extent(ptr, extent(layout.size()));
            return;
        };
        let release = BINS[index].with(|list| list.put(ptr, size));
        if !release.is_null() {
            RESERVE.put_slab(release.cast());
        }
    }
}
