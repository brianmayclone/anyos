//! File backing follows the address space through fork, partial unmap,
//! exec and exit. I/O uses a snapshot, never the VMA registry lock.

use super::{PhysAddr, VMA_REGISTRY};
#[cfg(target_arch = "x86_64")]
use crate::fs::vfs::file_pages::FilePages;
use crate::memory::virtual_mem::shared_dirty;
use crate::sync::mutex::{Mutex, MutexGuard};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// One reference per original mapping. Fork and split share the path.
struct Backing {
    path: String,
    #[cfg(target_arch = "x86_64")]
    pages: Option<Arc<FilePages>>,
    cookie: u64,
    readonly_prot: Option<u64>,
    writing: Mutex<()>,
    unsettled: AtomicBool,
}
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

impl Drop for Backing {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}

#[derive(Clone)]
pub(crate) struct Mapping {
    pub addr: u64,
    pub len: u64,
    pub file_offset: u64,
    backing: Arc<Backing>,
}

impl Mapping {
    pub fn cookie(&self) -> u64 {
        self.backing.cookie
    }

    pub fn readonly_prot(&self) -> Option<u64> {
        self.backing.readonly_prot
    }

    /// Held while pages go to the file. They count as unchanged from the start
    /// of that, so whoever finds no changed page waits for the end here.
    pub fn writing(&self) -> MutexGuard<'_, ()> {
        self.backing.writing.lock()
    }

    /// Whether pages went to the file that may not be safe on the disk yet.
    /// The caller holds `writing`, here and below.
    pub fn unsettled(&self) -> bool {
        self.backing.unsettled.load(Ordering::Relaxed)
    }

    pub fn set_unsettled(&self, unsettled: bool) {
        self.backing.unsettled.store(unsettled, Ordering::Relaxed);
    }

    fn holds(&self, other: &Mapping, page: u64) -> bool {
        self.addr <= page && page - self.addr < self.len && Arc::ptr_eq(&self.backing, &other.backing)
            && page - self.addr + self.file_offset == page.wrapping_sub(other.addr).wrapping_add(other.file_offset)
    }

    /// Call `f` while `page` belongs to this mapping. None if it has left,
    /// whatever is at the address now.
    pub fn with_page<T>(&self, pd: PhysAddr, page: u64, f: impl FnOnce() -> T) -> Option<T> {
        let reg = VMA_REGISTRY.lock();
        let proc = reg.iter().find(|p| p.pd == pd)?;
        proc.files.iter().any(|m| m.holds(self, page)).then(f)
    }

    /// Whether all of [start, end) still belongs to this mapping. Parts of it
    /// never overlap, so their lengths add up.
    pub fn remains(&self, pd: PhysAddr, start: u64, end: u64) -> bool {
        let reg = VMA_REGISTRY.lock();
        let Some(proc) = reg.iter().find(|p| p.pd == pd) else { return false };
        let held: u64 = proc.files.iter()
            .filter(|m| m.holds(self, m.addr.max(start)))
            .map(|m| (m.addr + m.len).min(end).saturating_sub(m.addr.max(start)))
            .sum();
        held >= end - start
    }

    /// Note a page of the current address space as unchanged. Tells whether it
    /// was changed, None if it is gone.
    pub fn clean_page(&self, pd: PhysAddr, page: u64) -> Option<bool> {
        self.with_page(pd, page, || shared_dirty::clean(page)).flatten()
    }

    /// Undo `clean_page` for a page that was not written.
    pub fn mark_page(&self, pd: PhysAddr, page: u64) {
        self.with_page(pd, page, || shared_dirty::mark(page));
    }

    /// Copy the start of a page. False if it is gone.
    pub fn copy_page(&self, pd: PhysAddr, page: u64, out: &mut [u8]) -> bool {
        self.with_page(pd, page, || shared_dirty::copy(page, out)) == Some(true)
    }

    /// Where to write back. None if the file is gone.
    pub fn path(&self) -> Option<String> {
        #[cfg(target_arch = "x86_64")]
        if let Some(pages) = &self.backing.pages {
            return pages.path();
        }
        Some(self.backing.path.clone())
    }

    #[cfg(target_arch = "x86_64")]
    pub fn pages(&self) -> Option<&Arc<FilePages>> {
        self.backing.pages.as_ref()
    }
}

pub(crate) fn any() -> bool {
    ACTIVE.load(Ordering::Acquire) != 0
}

pub(crate) fn register(pd: PhysAddr, addr: u64, len: u64, path: (String, u64), file_offset: u64,
                       readonly_prot: Option<u64>,
                       #[cfg(target_arch = "x86_64")] pages: Option<Arc<FilePages>>) -> bool {
    ACTIVE.fetch_add(1, Ordering::Release);
    let backing = Arc::new(Backing {
        path: path.0,
        #[cfg(target_arch = "x86_64")]
        pages,
        cookie: path.1,
        readonly_prot,
        writing: Mutex::new(()),
        unsettled: AtomicBool::new(false),
    });
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else {
        return false;
    };
    if proc.files.try_reserve(1).is_err() {
        return false;
    }
    proc.files.push(Mapping {
        addr,
        len,
        file_offset,
        backing,
    });
    true
}

/// Keep existing MAP_SHARED aliases coherent with positional writes on the
/// same open description, even when the user mapping is read-only. No VFS
/// operation may run under the registry or page table lock.
#[cfg(target_arch = "x86_64")]
pub(crate) fn mirror_write(pd: PhysAddr, cookie: u64, offset: u64, data: &[u8]) {
    let reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter().find(|p| p.pd == pd) else { return };
    for m in proc.files.iter().filter(|m| m.backing.cookie == cookie) {
        let mut start = offset.max(m.file_offset);
        let end = offset.saturating_add(data.len() as u64).min(m.file_offset.saturating_add(m.len));
        while start < end {
            let addr = m.addr + (start - m.file_offset);
            let len = (end - start).min(4096 - (addr & 4095)) as usize;
            let pos = (start - offset) as usize;
            crate::memory::virtual_mem::mirror_shared_page(addr, &data[pos..pos + len]);
            start += len as u64;
        }
    }
}

pub(crate) fn snapshot(pd: PhysAddr, start: u64, end: u64) -> Vec<Mapping> {
    let reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter().find(|p| p.pd == pd) else {
        return Vec::new();
    };
    proc.files
        .iter()
        .filter(|m| m.addr < end && start < m.addr + m.len)
        .cloned()
        .collect()
}

/// Whether a mapping in this range belongs to a descriptor without the right
/// to write.
pub(crate) fn opened_readonly(pd: PhysAddr, start: u64, end: u64) -> bool {
    let reg = VMA_REGISTRY.lock();
    reg.iter().find(|p| p.pd == pd).is_some_and(|proc| {
        proc.files.iter().any(|m| m.addr < end && start < m.addr + m.len && m.readonly_prot().is_some())
    })
}

pub(crate) fn relocate(pd: PhysAddr, old: u64, new: u64, len: u64) {
    let mut reg = VMA_REGISTRY.lock();
    if let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) {
        if let Some(mapping) = proc.files.iter_mut().find(|m| m.addr == old) {
            mapping.addr = new;
            mapping.len = len;
        }
    }
}

/// Remove a hole from the file registry before the virtual address is
/// reused. Keeping a stale mapping would write unrelated anonymous data
/// to the original file on the next msync or exit.
pub(super) fn remove(files: &mut Vec<Mapping>, start: u64, end: u64) {
    for i in (0..files.len()).rev() {
        let mapping = &mut files[i];
        let limit = mapping.addr + mapping.len;
        if limit <= start || mapping.addr >= end {
            continue;
        }
        if mapping.addr < start {
            mapping.len = start - mapping.addr;
            if end < limit {
                let right = Mapping {
                    addr: end,
                    len: limit - end,
                    file_offset: mapping.file_offset + end - mapping.addr,
                    backing: mapping.backing.clone(),
                };
                files.push(right);
            }
        } else if end < limit {
            mapping.file_offset += end - mapping.addr;
            mapping.addr = end;
            mapping.len = limit - end;
        } else {
            files.swap_remove(i);
        }
    }
}
