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
        let mut spins = 0u32;
        while self.locked.load(Ordering::Relaxed)
            || self
                .locked
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
        {
            core::hint::spin_loop();
            spins += 1;
            if spins == 1024 {
                spins = 0;
                crate::process::yield_cpu();
            }
        }
        let result = f(unsafe { &mut *self.list.get() });
        self.locked.store(false, Ordering::Release);
        result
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
            return map_aligned(layout.size().max(1).next_multiple_of(PAGE), layout.align());
        };
        let bin = &BINS[index];
        let ptr = bin.with(|list| list.take(size));
        if !ptr.is_null() {
            return ptr;
        }
        let slab = map_aligned(SLAB, SLAB).cast::<Slab>();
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
            (None, None) => layout.size().div_ceil(PAGE) == new_size.div_ceil(PAGE),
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
            crate::process::munmap(ptr, layout.size().max(1).next_multiple_of(PAGE));
            return;
        };
        let release = BINS[index].with(|list| list.put(ptr, size));
        if !release.is_null() {
            crate::process::munmap(release.cast(), SLAB);
        }
    }
}
