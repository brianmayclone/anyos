//! File mappings whose pages are read on first access: private ones, and views
//! that only read.
use super::*;
use crate::fs::vfs::mapped::{MappedFile, Shown};
use crate::memory::{address::VirtAddr, physical, virtual_mem, FRAME_SIZE};
use alloc::sync::Arc;

const PAGE: u64 = FRAME_SIZE as u64;
/// One fault maps the known pages within this aligned block.
const BLOCK: u64 = 64 * 1024;
/// And reads this much around a page that nobody has needed so far.
const READ: u64 = 256 * 1024;
/// Programs jump around in the code of a library and use a small part of it.
const READ_LIBRARY: u64 = BLOCK;
/// So much of a view is handled while the registry is held.
const ROUND: u64 = 1024 * 1024;

#[derive(Clone)]
struct Mapping {
    start: u64,
    end: u64,
    offset: u64,
    /// Until the mapping is listed in `linux_maps`, which knows mprotect.
    prot: u8,
    /// A view of a Windows section or a shared mapping. It shows later changes
    /// of the file.
    view: Option<Shown>,
    file: Arc<MappedFile>,
}

/// Sorted by address, without overlaps.
#[derive(Clone, Default)]
pub(super) struct Table(Vec<Mapping>);

impl Table {
    fn find(&self, addr: u64) -> Option<&Mapping> {
        self.0.get(self.0.partition_point(|m| m.end <= addr)).filter(|m| m.start <= addr)
    }

    pub(super) fn contains(&self, addr: u64) -> bool {
        self.find(addr).is_some()
    }

    pub(super) fn overlaps(&self, start: u64, end: u64) -> bool {
        self.0.get(self.0.partition_point(|m| m.end <= start)).is_some_and(|m| m.start < end)
    }

    /// The registry of files has a reference of its own, so nothing is
    /// closed here.
    pub(super) fn remove(&mut self, start: u64, end: u64) {
        let first = self.0.partition_point(|m| m.end <= start);
        let last = self.0.partition_point(|m| m.start < end);
        if first >= last {
            return;
        }
        let head = Some(self.0[first].clone()).filter(|m| m.start < start).map(|m| Mapping { end: start, ..m });
        let tail = Some(self.0[last - 1].clone()).filter(|m| m.end > end)
            .map(|m| Mapping { offset: m.offset + (end - m.start), start: end, ..m });
        self.0.splice(first..last, head.into_iter().chain(tail));
    }
}

/// Record a mapping of whole pages that are reserved and not present.
pub(crate) fn insert(pd: PhysAddr, start: u64, end: u64, offset: u64, prot: u8, view: bool, file: Arc<MappedFile>) -> bool {
    let view = view.then(|| Shown::new(&file));
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
    if !proc.vmas.next(start).is_some_and(|(lo, hi)| lo <= start && end <= hi)
        || proc.lazy.0.try_reserve(3).is_err()
    {
        return false;
    }
    proc.lazy.remove(start, end);
    let i = proc.lazy.0.partition_point(|m| m.end <= start);
    proc.lazy.0.insert(i, Mapping { start, end, offset, prot, view, file });
    true
}

/// Load the rest of a range. From then on its pages are ordinary ones, whose
/// protection can change. They no longer show later changes of the file. Only
/// for the current address space.
pub(crate) fn settle(pd: PhysAddr, start: u64, end: u64) -> bool {
    (start..end).step_by(ROUND as usize).all(|at| settle_part(pd, at, end.min(at + ROUND)))
}

fn settle_part(pd: PhysAddr, start: u64, end: u64) -> bool {
    let pages = || (start..end).step_by(FRAME_SIZE);
    let there = |page: u64| virtual_mem::is_page_mapped(VirtAddr::new(page));
    let mut tries = 0;
    loop {
        // Somebody who writes the file all the time has to wait in the end.
        let file = {
            let reg = VMA_REGISTRY.lock();
            let Some(proc) = reg.iter().find(|p| p.pd == pd) else { return false };
            let first = proc.lazy.0.partition_point(|m| m.end <= start);
            proc.lazy.0.get(first).filter(|m| m.start < end && tries >= 4).map(|m| m.file.clone())
        };
        tries += 1;
        if !pages().all(|page| there(page) || fault(pd, page) == Some(true)) {
            return false;
        }
        let steady = file.as_ref().map(|file| file.steady.lock());
        if (file.is_none() || pages().all(|page| there(page) || bring_steady(pd, page, file.as_ref()) == Some(true)))
            && take(pd, start, end)
        {
            return true;
        }
        drop(steady);
        // A change of the file has removed pages meanwhile.
        if tries > 16 {
            return false;
        }
    }
}

/// Make the pages of a range ordinary ones if all of them are there.
fn take(pd: PhysAddr, start: u64, end: u64) -> bool {
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
    if proc.lazy.0.try_reserve(2).is_err()
        || !(start..end).step_by(FRAME_SIZE).all(|page| virtual_mem::is_page_mapped(VirtAddr::new(page)))
    {
        return false;
    }
    proc.lazy.remove(start, end);
    true
}

/// The same for another process. The caller changes the protection next.
pub(crate) fn settle_other(pd: PhysAddr, start: u64, end: u64) -> bool {
    let there = |page| virtual_mem::foreign::entry(pd, page) & 1 != 0;
    for _ in 0..16 {
        let mut missing = Some(start);
        while let Some(page) = missing {
            missing = with_space(pd, || (page..end).step_by(FRAME_SIZE).take(256).find(|&at| !there(at)).unwrap_or(page + 256 * PAGE))
                .filter(|&at| at < end);
            let Some(at) = missing else { break };
            match with_space(pd, || there(at)) {
                Some(true) => {}
                Some(false) => match bring(pd, at) {
                    Some(true) => {}
                    Some(false) => return false,
                    // No such page. The caller finds out what it is.
                    None => missing = Some(at + PAGE).filter(|&next| next < end),
                },
                None => return false,
            }
        }
        let mut reg = VMA_REGISTRY.lock();
        let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
        if proc.lazy.0.try_reserve(2).is_err() {
            return false;
        }
        if (start..end).step_by(FRAME_SIZE).all(|page| !proc.lazy.contains(page) || there(page)) {
            proc.lazy.remove(start, end);
            return true;
        }
    }
    false
}

/// Start, end and access of the mapping at this address or the next one, no
/// matter which of its pages are loaded.
pub(crate) fn next(pd: PhysAddr, addr: u64) -> Option<(u64, u64, u8)> {
    let reg = VMA_REGISTRY.lock();
    let proc = reg.iter().find(|p| p.pd == pd)?;
    let mapping = proc.lazy.0.get(proc.lazy.0.partition_point(|m| m.end <= addr))?;
    Some((mapping.start, mapping.end, access(proc, mapping, mapping.start)))
}

fn find(pd: PhysAddr, addr: u64) -> Option<(Mapping, u8)> {
    let reg = VMA_REGISTRY.lock();
    let proc = reg.iter().find(|p| p.pd == pd)?;
    let mapping = proc.lazy.find(addr)?;
    Some((mapping.clone(), access(proc, mapping, addr)))
}

/// Read a page of another process that it has not needed so far, or a part
/// of one. None if the address belongs to no file.
pub(crate) fn peek(pd: PhysAddr, addr: u64, out: &mut [u8]) -> Option<bool> {
    let (mapping, _) = find(pd, addr)?;
    let offset = mapping.offset + (addr - mapping.start);
    out.fill(0);
    Some(mapping.file.read(offset, offset & !(PAGE - 1), out).is_some())
}

/// Load one page, also of another process. None if the address belongs to no
/// file, false if the page cannot be read. Otherwise look again: somebody
/// else may have been faster.
pub(crate) fn bring(pd: PhysAddr, addr: u64) -> Option<bool> {
    let (mapping, _) = find(pd, addr)?;
    let _steady = mapping.file.steady.lock();
    bring_steady(pd, addr & !(PAGE - 1), None)
}

/// The caller holds `steady` of this file.
fn bring_steady(pd: PhysAddr, page: u64, file: Option<&Arc<MappedFile>>) -> Option<bool> {
    let (mapping, prot) = find(pd, page)?;
    if file.is_some_and(|file| !Arc::ptr_eq(file, &mapping.file)) {
        return Some(false);
    }
    let offset = mapping.offset + (page - mapping.start);
    let Some((data, _)) = load(&mapping.file, offset, PAGE, offset) else { return Some(false) };
    let mut frames = physical::UserFrames::new(1);
    let tag = tag(&mapping.file, offset / PAGE);
    if virtual_mem::file_cow::map_lazy(pd, page, prot, tag, &data, &mut frames, &mapping.file, offset) {
        crate::task::scheduler::adjust_space_user_pages(pd, 1);
    }
    Some(true)
}

/// This part of the file has new content. Views that only read load its pages
/// again. In rounds, so that no processor waits long for the registry.
pub(crate) fn renew(file: &Arc<MappedFile>, range: core::ops::Range<u64>) {
    let (first, last) = (range.start & !(PAGE - 1), range.end.checked_next_multiple_of(PAGE).unwrap_or(u64::MAX));
    let mut spaces = Vec::new();
    loop {
        let reg = VMA_REGISTRY.lock();
        if reg.len() <= spaces.capacity() {
            spaces.extend(reg.iter().map(|p| p.pd));
            break;
        }
        let count = reg.len() + 8;
        drop(reg);
        spaces = Vec::with_capacity(count);
    }
    for pd in spaces {
        let mut at = 0;
        loop {
            let reg = VMA_REGISTRY.lock();
            let Some(proc) = reg.iter().find(|p| p.pd == pd) else { break };
            let next = proc.lazy.0[proc.lazy.0.partition_point(|m| m.end <= at)..].iter()
                .find(|m| m.view.is_some() && m.prot & 2 == 0 && Arc::ptr_eq(&m.file, file));
            let Some(mapping) = next else { break };
            // Where this part of the file is in the mapping.
            let place = |offset: u64| mapping.end.min(mapping.start.saturating_add(offset.saturating_sub(mapping.offset)));
            let (start, end) = (at.max(place(first)), place(last));
            if start >= end {
                at = mapping.end;
                continue;
            }
            at = end.min(start + ROUND);
            let count = virtual_mem::foreign::discard(pd, start, at);
            drop(reg);
            if count != 0 {
                crate::task::scheduler::adjust_space_user_pages(pd, -count);
            }
        }
    }
}

/// Access that is allowed at an address of this mapping now.
fn access(proc: &ProcessVmas, mapping: &Mapping, addr: u64) -> u8 {
    let regions = &proc.maps.regions;
    regions.get(regions.partition_point(|m| m.end <= addr)).filter(|m| m.start <= addr)
        .map_or(mapping.prot, |m| m.prot)
}

/// Run `f` if the page still belongs to this place of this file and has this
/// protection. No I/O in there, this holds the registry.
pub(in crate::memory) fn with_page<T>(
    pd: PhysAddr, addr: u64, file: &Arc<MappedFile>, offset: u64, prot: u8, f: impl FnOnce() -> Option<T>,
) -> Option<T> {
    let reg = VMA_REGISTRY.lock();
    let proc = reg.iter().find(|p| p.pd == pd)?;
    let mapping = proc.lazy.find(addr).filter(|_| !proc.is_leaving(addr, addr + 1))?;
    if !Arc::ptr_eq(&mapping.file, file) || mapping.offset + (addr - mapping.start) != offset
        || access(proc, mapping, addr) != prot
    {
        return None;
    }
    f()
}

/// Where `file_cow` finds a page of a file.
pub(in crate::memory) fn tag(file: &MappedFile, page: u64) -> u32 {
    file.tag.wrapping_add(page as u32) ^ (page >> 32) as u32
}

/// Read whole pages, blank after the end of the file. Returns also how much
/// of it is content. None if the content of `page` cannot be had.
fn load(file: &MappedFile, offset: u64, len: u64, page: u64) -> Option<(Vec<u8>, usize)> {
    let mut data = Vec::new();
    data.try_reserve_exact(len as usize).ok()?;
    data.resize(len as usize, 0u8);
    let size = file.read(offset, page, &mut data)?;
    Some((data, size))
}

/// Load the page at `addr` and its neighbours. None if it is no such page.
/// Only for the current address space.
pub(in crate::memory) fn fault(pd: PhysAddr, addr: u64) -> Option<bool> {
    let page = addr & !(PAGE - 1);
    // A concurrent mprotect makes the first attempt useless.
    for _ in 0..4 {
        let (mapping, prot) = find(pd, page)?;
        if virtual_mem::is_page_mapped(VirtAddr::new(page)) {
            return Some(true);
        }
        if prot & 7 == 0 {
            return Some(false);
        }
        if crate::fs::vfs::mapped::would_deadlock() || !crate::arch::hal::interrupts_enabled() {
            // A caller that touches user memory under a lock. Fail the access
            // instead of the whole system.
            crate::serial_println!("[memory] file page {:#x} needed under a lock", page);
            return Some(false);
        }
        let mut frames = physical::UserFrames::new(0);
        // The part of the mapping within the aligned block around the page.
        let around = |block: u64| {
            let first = page & !(block - 1);
            (mapping.start.max(first), mapping.end.min(first + block))
        };
        let place = |at: u64| mapping.offset + (at - mapping.start);
        let file = &mapping.file;
        let number = place(page) / PAGE;
        let mut installed = 0;
        let (known, changes) = {
            let kept = file.kept.lock();
            (kept.as_ref().map(|kept| kept.has(number)), file.changes.load(core::sync::atomic::Ordering::Acquire))
        };
        if known == Some(false) {
            let (start, end) = around(if file.is_library() { READ_LIBRARY } else { READ });
            let Some((data, size)) = load(file, place(start), end - start, place(page)) else { return Some(false) };
            frames = physical::UserFrames::new((end - start) / PAGE);
            // What was read before a write is not kept.
            let mut kept = file.kept.lock();
            if let Some(kept) = kept.as_mut().filter(|_| file.changes.load(core::sync::atomic::Ordering::Acquire) == changes) {
                for (i, bytes) in data.chunks_exact(FRAME_SIZE).enumerate() {
                    if i * FRAME_SIZE < size {
                        let n = place(start) / PAGE + i as u64;
                        kept.add(n, file.pages(), tag(file, n), bytes, &mut frames);
                    }
                }
            }
        }
        if let Some(kept) = file.kept.lock().as_ref() {
            let (start, end) = around(BLOCK);
            for at in (start..end).step_by(FRAME_SIZE) {
                if kept.has(place(at) / PAGE) && !virtual_mem::is_page_mapped(VirtAddr::new(at)) {
                    installed += virtual_mem::file_cow::map_kept(pd, at, prot, kept, file, place(at)) as i32;
                }
            }
        }
        // Not kept: after the end, no memory for the list, or the file changes.
        if !virtual_mem::is_page_mapped(VirtAddr::new(page)) {
            let _steady = file.steady.lock();
            let Some((data, size)) = load(file, place(page), PAGE, place(page)) else { return Some(false) };
            // A view has nothing to show there.
            if size == 0 && mapping.view.is_some() {
                return Some(false);
            }
            frames = physical::UserFrames::new(1);
            installed += virtual_mem::file_cow::map_lazy(
                pd, page, prot, tag(file, number), &data, &mut frames, file, place(page)) as i32;
        }
        drop(frames);
        if installed != 0 {
            crate::task::scheduler::adjust_current_user_pages(installed);
        }
        if virtual_mem::is_page_mapped(VirtAddr::new(page)) {
            return Some(true);
        }
    }
    Some(false)
}

/// Is this an address of such a mapping that may be read?
pub(crate) fn allowed(addr: u64) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return false };
    let reg = VMA_REGISTRY.lock();
    reg.iter().find(|p| p.pd == pd)
        .is_some_and(|proc| proc.lazy.find(addr).is_some_and(|m| access(proc, m, addr) & 7 != 0))
}
