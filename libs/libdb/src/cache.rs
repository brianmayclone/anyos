//! Pages of a database in memory. Changed ones stay here until all of them go
//! to the disk together, so the file never holds a half finished change.

use alloc::alloc::{alloc, handle_alloc_error, Layout};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::journal::Change;
use crate::types::PAGE_SIZE;

/// Unchanged pages that are kept.
const CAPACITY: usize = 64;

struct CachedPage {
    data: Box<[u8; PAGE_SIZE]>,
    used: u64,
    dirty: bool,
}

pub struct PageCache {
    pages: BTreeMap<u32, CachedPage>,
    dirty: usize,
    clock: u64,
    /// The database has no file, so nothing may be dropped.
    in_memory: bool,
}

/// A copy on the heap that never lies on the small stacks of some programs.
fn boxed(data: &[u8; PAGE_SIZE]) -> Box<[u8; PAGE_SIZE]> {
    let layout = Layout::new::<[u8; PAGE_SIZE]>();
    unsafe {
        let page = alloc(layout) as *mut [u8; PAGE_SIZE];
        if page.is_null() {
            handle_alloc_error(layout);
        }
        core::ptr::copy_nonoverlapping(data, page, 1);
        Box::from_raw(page)
    }
}

impl PageCache {
    pub fn new(in_memory: bool) -> Self {
        PageCache { pages: BTreeMap::new(), dirty: 0, clock: 0, in_memory }
    }

    pub fn get(&mut self, page_num: u32) -> Option<&[u8; PAGE_SIZE]> {
        self.clock += 1;
        let page = self.pages.get_mut(&page_num)?;
        page.used = self.clock;
        Some(&page.data)
    }

    pub fn put(&mut self, page_num: u32, data: &[u8; PAGE_SIZE], dirty: bool) {
        self.clock += 1;
        if let Some(page) = self.pages.get_mut(&page_num) {
            page.data.copy_from_slice(data);
            page.used = self.clock;
            self.dirty += (dirty && !page.dirty) as usize;
            page.dirty |= dirty;
            return;
        }
        if !self.in_memory && self.pages.len() - self.dirty >= CAPACITY {
            let oldest = self.pages.iter().filter(|(_, p)| !p.dirty).min_by_key(|(_, p)| p.used).map(|(n, _)| *n);
            if let Some(oldest) = oldest {
                self.pages.remove(&oldest);
            }
        }
        self.dirty += dirty as usize;
        self.pages.insert(page_num, CachedPage { data: boxed(data), used: self.clock, dirty });
    }

    /// The changed pages in the order of the file.
    pub fn changes(&self) -> Vec<Change<'_>> {
        self.pages.iter().filter(|(_, p)| p.dirty).map(|(n, p)| (*n, &*p.data)).collect()
    }

    pub fn dirty(&self) -> usize {
        self.dirty
    }

    /// All changes are on the disk now.
    pub fn written(&mut self) {
        for page in self.pages.values_mut() {
            page.dirty = false;
        }
        self.dirty = 0;
        while !self.in_memory && self.pages.len() > CAPACITY {
            self.pages.pop_last();
        }
    }

    pub fn clear(&mut self) {
        self.pages.clear();
        self.dirty = 0;
    }
}
