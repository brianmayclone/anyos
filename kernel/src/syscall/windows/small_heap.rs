//! Per-address-space WXE heap pages. Keep slot lengths and ownership out of
//! guest memory. A page is published only after mmap, and retired from both
//! indexes before munmap. No user access or mapping work under the table lock.
use super::{current_process_pd, PAGE_SIZE, WXE_PROCESSES};
use alloc::{collections::BTreeMap, vec::Vec};

pub(super) const MAX: u64 = PAGE_SIZE / 2;
const MIN: u64 = 32;
const SLOTS: usize = (PAGE_SIZE / MIN) as usize;

const CLASSES: usize = (MAX / MIN).ilog2() as usize + 1;
fn class(stride: u64) -> usize {
    (stride / MIN).trailing_zeros() as usize
}

struct Page {
    // Valid while this page has at least one free slot.
    index: usize,
    stride: u64,
    free: u128,
    sizes: [u16; SLOTS],
}

impl Page {
    fn new(stride: u64, index: usize) -> Self {
        Self {
            index,
            stride,
            free: u128::MAX >> (SLOTS as u64 - PAGE_SIZE / stride),
            sizes: [0; SLOTS],
        }
    }

    fn slot(&self, ptr: u64) -> Option<usize> {
        let offset = ptr % PAGE_SIZE;
        let slot = (offset / self.stride) as usize;
        (offset % self.stride == 0 && self.sizes[slot] != 0).then_some(slot)
    }
}

#[derive(Default)]
pub(super) struct Pool {
    pages: BTreeMap<u64, Page>,
    large: BTreeMap<u64, u64>, // allocation base -> requested size
    // LIFO per size class avoids a second tree search and tree-node
    // allocations while holding the process lock on every full/partial change.
    available: [Vec<u64>; CLASSES],
}

impl Pool {
    fn take(&mut self, size: u64, fresh: Option<u64>) -> Option<u64> {
        let stride = size.max(MIN).next_power_of_two();
        let available = &mut self.available[class(stride)];
        let base = if let Some(base) = fresh {
            self.pages.insert(base, Page::new(stride, available.len()));
            available.push(base);
            base
        } else {
            *available.last()?
        };
        let page = self.pages.get_mut(&base)?;
        let slot = page.free.trailing_zeros() as usize;
        page.free &= page.free - 1;
        page.sizes[slot] = size as u16;
        if page.free == 0 {
            available.pop();
        }
        Some(base + slot as u64 * stride)
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn bounds(&self, page: u64) -> Option<(u64, u64)> {
        if self.pages.contains_key(&page) {
            return Some((page, page + PAGE_SIZE));
        }
        let (&start, &size) = self.large.range(..=page).next_back()?;
        let end = start + super::align_up(size, PAGE_SIZE);
        (page < end).then_some((start, end))
    }

    // Some(0) distinguishes a free or interior slot from a non-pool address.
    fn size(&self, ptr: u64) -> Option<u64> {
        let page = self.pages.get(&(ptr & !(PAGE_SIZE - 1)))?;
        Some(page.slot(ptr).map_or(0, |i| page.sizes[i] as u64))
    }

    /// The first live block behind an address, for HeapWalk.
    fn after(&self, ptr: u64) -> Option<u64> {
        let large = self.large.range(ptr + 1..).next().map(|(&base, _)| base);
        let small = self.pages.range(ptr & !(PAGE_SIZE - 1)..).find_map(|(&base, page)| {
            page.sizes.iter().enumerate().filter(|(_, &size)| size != 0)
                .map(|(slot, _)| base + slot as u64 * page.stride).find(|&block| block > ptr)
        });
        large.into_iter().chain(small).min()
    }

    fn release(&mut self, ptr: u64) -> Option<bool> {
        let base = ptr & !(PAGE_SIZE - 1);
        let page = self.pages.get_mut(&base)?;
        let Some(slot) = page.slot(ptr) else {
            return Some(false);
        };
        let available = &mut self.available[class(page.stride)];
        let full = page.free == 0;
        page.free |= 1u128 << slot;
        page.sizes[slot] = 0;
        if page.free.count_ones() as u64 == PAGE_SIZE / page.stride {
            // At least two slots per page, so an empty page was already
            // listed before this release. Repair the moved page's index.
            let index = page.index;
            available.swap_remove(index);
            if let Some(moved) = available.get(index) {
                self.pages.get_mut(moved).unwrap().index = index;
            }
            self.pages.remove(&base);
            return Some(true);
        }
        if full {
            page.index = available.len();
            available.push(base);
        }
        Some(false)
    }
}

fn with_pool<T>(f: impl FnOnce(&mut Pool) -> Option<T>) -> Option<T> {
    let pd = current_process_pd()?;
    let mut table = WXE_PROCESSES.lock();
    f(&mut table.iter_mut().find(|p| p.pd == pd)?.pool)
}

pub(super) fn take(size: u64, fresh: Option<u64>) -> Option<u64> {
    with_pool(|pool| pool.take(size, fresh))
}
pub(super) fn size(ptr: u64) -> Option<u64> {
    with_pool(|pool| pool.size(ptr).or_else(|| pool.large.get(&ptr).copied()))
}
pub(super) const NEXT: u32 = 0x0327;
/// The address of the first live block behind `ptr`, 0 after the last one.
pub(super) fn next(ptr: u64) -> u64 {
    with_pool(|pool| pool.after(ptr.min(u64::MAX - 1))).unwrap_or(0)
}
/// Return the mapping to unmap outside the process lock. A retained page
/// has no mapping to release. Look up large blocks in the same critical
/// section so one free never locks the global table twice.
pub(super) fn release(ptr: u64) -> Option<Option<(u64, u64)>> {
    with_pool(|pool| match pool.release(ptr) {
        Some(true) => Some(Some((ptr & !(PAGE_SIZE - 1), PAGE_SIZE))),
        Some(false) => Some(None),
        None => pool
            .large
            .remove(&ptr)
            .map(|size| Some((ptr, super::align_up(size, PAGE_SIZE)))),
    })
}

pub(super) fn track_large(base: u64, size: u64) -> bool {
    with_pool(|pool| {
        pool.large.insert(base, size);
        Some(())
    })
    .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_visits_every_live_block_once() {
        let mut pool = Pool::default();
        let first = pool.take(40, Some(0x10000)).unwrap();
        let second = pool.take(40, None).unwrap();
        let third = pool.take(100, Some(0x30000)).unwrap();
        pool.large.insert(0x20000, 9000);
        pool.release(first);
        assert_eq!(pool.after(0), Some(second));
        assert_eq!(pool.after(second), Some(0x20000));
        assert_eq!(pool.after(0x20000), Some(third));
        assert_eq!(pool.after(third), None);
    }
}
