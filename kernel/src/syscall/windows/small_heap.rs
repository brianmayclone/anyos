//! Per-address-space WXE heap pages. Keep slot lengths and ownership out of
//! guest memory. A page is published only after mmap, and retired from both
//! indexes before munmap. No user access or mapping work under the table lock.
use super::{current_process_pd, PAGE_SIZE, WXE_PROCESSES};
use alloc::collections::{BTreeMap, BTreeSet};

pub(super) const MAX: u64 = PAGE_SIZE / 2;
const MIN: u64 = 32;
const SLOTS: usize = (PAGE_SIZE / MIN) as usize;

struct Page {
    stride: u64,
    free: u128,
    sizes: [u16; SLOTS],
}

impl Page {
    fn new(stride: u64) -> Self {
        Self {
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
    available: BTreeSet<(u64, u64)>,
}

impl Pool {
    fn take(&mut self, size: u64, fresh: Option<u64>) -> Option<u64> {
        let stride = size.max(MIN).next_power_of_two();
        let base = if let Some(base) = fresh {
            self.pages.insert(base, Page::new(stride));
            self.available.insert((stride, base));
            base
        } else {
            self.available
                .range((stride, 0)..=(stride, u64::MAX))
                .next()?
                .1
        };
        let page = self.pages.get_mut(&base)?;
        let slot = page.free.trailing_zeros() as usize;
        page.free &= page.free - 1;
        page.sizes[slot] = size as u16;
        if page.free == 0 {
            self.available.remove(&(stride, base));
        }
        Some(base + slot as u64 * stride)
    }

    // Some(0) distinguishes a free or interior slot from a non-pool address.
    fn size(&self, ptr: u64) -> Option<u64> {
        let page = self.pages.get(&(ptr & !(PAGE_SIZE - 1)))?;
        Some(page.slot(ptr).map_or(0, |i| page.sizes[i] as u64))
    }

    fn release(&mut self, ptr: u64) -> Option<bool> {
        let base = ptr & !(PAGE_SIZE - 1);
        let page = self.pages.get_mut(&base)?;
        let Some(slot) = page.slot(ptr) else {
            return Some(false);
        };
        let key = (page.stride, base);
        let full = page.free == 0;
        page.free |= 1u128 << slot;
        page.sizes[slot] = 0;
        if page.free.count_ones() as u64 == PAGE_SIZE / page.stride {
            self.available.remove(&key);
            self.pages.remove(&base);
            return Some(true);
        }
        if full {
            self.available.insert(key);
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
    with_pool(|pool| pool.size(ptr))
}
pub(super) fn release(ptr: u64) -> Option<bool> {
    with_pool(|pool| pool.release(ptr))
}
