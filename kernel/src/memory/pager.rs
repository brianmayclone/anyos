//! Reclaim private anonymous pages in the current x86_64 address space.
//!
//! The VMA owns immutable swap images. Fork shares the images, fault-in
//! creates a private copy and the last reference returns the slot. There
//! is no disk I/O under the VMA, scheduler or page-table spinlocks.
//! Only a sole user of the address space may evict. This avoids racing a
//! sibling's user copy or DMA and never swaps kernel, device or CoW pages.
use super::{
    address::{PhysAddr, VirtAddr},
    physical, physmap, swap, virtual_mem as vm, vma, FRAME_SIZE,
};
use crate::task::scheduler;
use alloc::{collections::BTreeMap, sync::Arc};

const PAGE: u64 = FRAME_SIZE as u64;
const SCAN_PAGES: u64 = 512;
const BATCH: usize = 16;

struct Image(swap::SwapSlot);
impl Drop for Image {
    fn drop(&mut self) {
        let _ = swap::free_slot(self.0);
    }
}

#[derive(Default, Clone)]
pub(super) struct SwapMap {
    ranges: vma::Ranges,
    /// Ranges of mlock, whose pages stay resident.
    locked: vma::Ranges,
    pages: BTreeMap<u64, Arc<Image>>,
    /// Pages that came back during a fork. Its child can have missed them.
    returned: BTreeMap<u64, Arc<Image>>,
    cursor: u64,
}

impl SwapMap {
    pub(super) fn discard(&mut self, start: u64, end: u64) {
        self.ranges.remove(start, end);
        self.locked.remove(start, end);
        while let Some((&page, _)) = self.pages.range(start..end).next() {
            self.pages.remove(&page);
        }
        self.returned.retain(|page, _| !(start..end).contains(page));
    }

    fn forget(&mut self, page: u64) {
        self.pages.remove(&page);
        self.returned.remove(&page);
    }

    fn scan(&mut self) -> Option<(u64, u64)> {
        let (lo, hi) = self.ranges.next(self.cursor).or_else(|| {
            self.cursor = 0;
            self.ranges.next(0)
        })?;
        let start = lo.max(self.cursor);
        self.cursor = hi.min(start + SCAN_PAGES * PAGE);
        Some((start, self.cursor))
    }

    /// Tracked private memory whose contents are not in the swap file.
    pub(super) fn blank(&self, page: u64) -> bool {
        self.includes(page) && !self.pages.contains_key(&page)
    }

    fn includes(&self, addr: u64) -> bool {
        self.ranges.contains(addr)
    }

    /// Whether any page of the range is swapped out.
    pub(super) fn holds(&self, start: u64, end: u64) -> bool {
        self.pages.range(start..end).next().is_some()
    }

    fn evictable(&self, addr: u64) -> bool {
        self.includes(addr) && !self.locked.contains(addr)
    }

    /// A child of fork does not inherit the locks of its parent. A page that
    /// the kernel brought back after the page tables were copied is still on
    /// the disk for the child.
    pub(super) fn for_child(&mut self, child: PhysAddr) -> Self {
        let returned = core::mem::take(&mut self.returned);
        let mut map = Self { locked: Default::default(), ..self.clone() };
        for (page, image) in returned {
            if map.includes(page) && vm::foreign::entry(child, page) & 1 == 0 {
                map.pages.entry(page).or_insert(image);
            }
        }
        map
    }
}

/// Keep the pages of a page-aligned range resident, or allow eviction again.
/// Locks do not nest. False means the range could not be recorded, or that the
/// process would have more than `most` bytes locked. Then nothing changes.
pub fn set_locked(start: u64, end: u64, lock: bool, most: u64) -> bool {
    scheduler::current_thread_page_directory()
        .and_then(|pd| vma::with_swap(pd, |m| {
            let mut locked = m.locked.clone();
            locked.remove(start, end);
            if lock && (locked.bytes() + (end - start) > most || !locked.insert(start, end)) {
                return false;
            }
            m.locked = locked;
            true
        }))
        .unwrap_or(false)
}

/// Number of swapped-out pages, without touching or restoring their images.
pub(crate) fn swapped_pages(pd: PhysAddr) -> u64 {
    vma::with_swap(pd, |map| map.pages.len() as u64).unwrap_or(0)
}

/// Opt in only anonymous private mappings whose owner may fault them back.
pub fn track(addr: u64, len: u64) {
    if let Some(pd) = scheduler::current_thread_page_directory() {
        let end = (addr + len).next_multiple_of(PAGE);
        vma::with_swap(pd, |m| m.ranges.insert(addr, end));
    }
}

fn evict(pd: PhysAddr, addr: u64) -> Result<bool, swap::SwapError> {
    let va = VirtAddr::new(addr);
    let mut pte = vm::read_pte(va);
    if pte & vm::PTE_COW != 0 && vm::try_reclaim_exclusive_cow(va) {
        pte = vm::read_pte(va);
    }
    if pte & (7 | vm::PTE_COW | vm::PTE_VRAM | vm::PTE_SHARED | vm::PTE_GUEST_RAM) != 7 {
        return Ok(false);
    }
    let Some(phys) = vm::virt_to_phys(va).map(PhysAddr::new) else {
        return Ok(false);
    };
    let Some(ptr) = physmap::phys_to_virt(phys) else {
        return Ok(false);
    };
    let image = Arc::new(Image(swap::allocate_slot()?));
    // The address space has no other runnable thread and the calling thread
    // stays in kernel mode until the write completes. Keep the PTE present
    // until the backing store has accepted the whole page.
    swap::write_page(image.0, unsafe { &*(ptr as *const [u8; FRAME_SIZE]) })?;
    let removed = vma::with_swap(pd, |m| {
        if !m.evictable(addr) || vm::read_pte(va) != pte {
            return false;
        }
        m.pages.insert(addr, image);
        vm::unmap_page(va);
        invalidate_inactive_cpus();
        true
    })
    .unwrap_or(false);
    if removed {
        physical::free_frame(phys);
        scheduler::adjust_current_user_pages(-1);
    }
    Ok(removed)
}

// The VMA lock keeps this CPU stable across INVLPG and publication. There
// is no live sibling, but a past CPU can still cache our PCID until migration.
fn invalidate_inactive_cpus() {
    let pcid = vm::current_pcid();
    if pcid != 0 {
        crate::arch::x86::smp::pcid_mark_flush_pending_all_cpus(pcid);
    }
}

/// Drop private anonymous contents while keeping the reservation. Subsequent
/// faults must return zero, including for previously evicted pages.
pub fn dontneed(addr: u64, len: u64) -> Result<(), swap::SwapError> {
    let end = addr
        .checked_add(len)
        .filter(|&v| v <= 1 << 47 && addr % PAGE == 0)
        .ok_or(swap::SwapError::Invalid)?;
    if addr == end {
        return Ok(());
    }
    let pd = scheduler::current_thread_page_directory().ok_or(swap::SwapError::Invalid)?;
    if scheduler::has_live_pd_siblings() {
        return dontneed_shared(pd, addr, end);
    }
    let mut resident = 0;
    for page in (addr..end).step_by(FRAME_SIZE) {
        let removed = vma::with_swap(pd, |m| {
            if !m.includes(page) {
                return None;
            }
            m.forget(page);
            let pte = vm::take_page(VirtAddr::new(page));
            if pte & 1 != 0 {
                invalidate_inactive_cpus();
            }
            Some(pte)
        })
        .flatten();
        let Some(pte) = removed else {
            scheduler::adjust_current_user_pages(-resident);
            return Err(swap::SwapError::NotFound);
        };
        if pte & 1 != 0 {
            vm::release_user_frame(pte);
            resident += 1;
        }
    }
    scheduler::adjust_current_user_pages(-resident);
    Ok(())
}

/// The same while other threads of the process run. As in munmap, a frame may
/// only get a new owner when no processor can reach it any more. An access in
/// the meantime, also by the kernel, takes a new page of zeros.
fn dontneed_shared(pd: PhysAddr, start: u64, end: u64) -> Result<(), swap::SwapError> {
    let mut page = start;
    let mut result = Ok(());
    while page < end && result.is_ok() {
        let (mut taken, mut count) = ([0u64; 128], 0);
        result = vma::with_swap(pd, |m| {
            // Give others a chance at the registry after 2 MiB.
            let limit = end.min(page + 512 * PAGE);
            while page < limit && count < taken.len() {
                if !m.includes(page) {
                    return Err(swap::SwapError::NotFound);
                }
                if !m.pages.is_empty() || !m.returned.is_empty() {
                    m.forget(page);
                }
                match vm::take_private_page(VirtAddr::new(page)) {
                    Some(pte) if pte & 1 != 0 => {
                        taken[count] = pte;
                        count += 1;
                    }
                    Some(_) => {}
                    None => return Err(swap::SwapError::Busy),
                }
                page += PAGE;
            }
            Ok(())
        })
        .unwrap_or(Err(swap::SwapError::NotFound));
        if count != 0 {
            vm::flush_user_translations();
            vm::release_user_frames(&taken[..count]);
            scheduler::adjust_current_user_pages(-(count as i32));
        }
    }
    result
}

/// Linux MADV_PAGEOUT is advisory. Ineligible mappings stay resident.
pub fn pageout(addr: u64, len: u64) -> Result<usize, swap::SwapError> {
    let Some(pd) = scheduler::current_thread_page_directory() else {
        return Err(swap::SwapError::Invalid);
    };
    if scheduler::has_live_pd_siblings() {
        return Ok(0);
    }
    let end = addr
        .checked_add(len)
        .filter(|v| *v <= 0x0000_8000_0000_0000)
        .ok_or(swap::SwapError::Invalid)?;
    if addr % PAGE != 0 {
        return Err(swap::SwapError::Invalid);
    }
    let mut count = 0;
    for page in (addr..end).step_by(FRAME_SIZE) {
        if !vma::contains_addr(pd, page) {
            return Err(swap::SwapError::NotFound);
        }
        if vma::with_swap(pd, |m| m.evictable(page)) == Some(true) && evict(pd, page)? {
            count += 1;
        }
    }
    Ok(count)
}

/// Frames to leave for fault handling and process teardown under pressure.
pub(super) fn reserve_frames() -> usize {
    (physical::total_frames() / 8).min(16384)
}

/// Bounded scan, before returning to user mode. Avoid reclaiming pages
/// already validated as part of a kernel copy or while holding VM locks.
pub fn reclaim_if_low(fault: u64) {
    let low = reserve_frames();
    let free = physical::free_frame_count();
    if free >= 2 * low {
        return;
    }
    crate::memory::stacks::release_warm();
    if swap::stats().free_pages == 0 {
        return;
    }
    // anyOS uses bounded reclaim, not an OOM killer. Bias only the
    // faulting address space. Keep the emergency reserve even at -1000.
    let adj = scheduler::current_linux_identity().oom_score_adj() as isize;
    let low = (low as isize + low as isize * adj / 2000) as usize;
    if free >= low { return; }
    let Some(pd) = scheduler::current_thread_page_directory() else {
        return;
    };
    if scheduler::has_live_pd_siblings() {
        return;
    }
    // Leave half the reserve for fault-in. Otherwise a sequential scan
    // repeatedly evicts the very next page it is about to read.
    let page = fault & !(PAGE - 1);
    if free >= low / 2 && vma::with_swap(pd, |m| m.pages.contains_key(&page)) == Some(true) {
        return;
    }
    let mut reclaimed = 0;
    for _ in 0..4 {
        let Some((lo, hi)) = vma::with_swap(pd, |m| m.scan()).flatten() else {
            return;
        };
        for addr in (lo..hi).step_by(FRAME_SIZE) {
            if vma::with_swap(pd, |m| m.evictable(addr)) != Some(true) {
                continue;
            }
            match evict(pd, addr) {
                Ok(true) => reclaimed += 1,
                Ok(false) => continue,
                Err(_) => return,
            }
            if reclaimed == BATCH {
                vma::with_swap(pd, |m| m.cursor = addr + PAGE);
                return;
            }
        }
    }
}

/// None means a normal demand-zero page. Never convert an I/O failure to
/// a zero page. The image remains available for another fault.
pub fn restore(pd: PhysAddr, addr: u64) -> Option<bool> {
    let image = vma::with_swap(pd, |m| m.pages.get(&addr).cloned()).flatten()?;
    let Some(phys) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) else {
        return Some(false);
    };
    let loaded = physmap::phys_to_virt(phys).is_some_and(|ptr| {
        // Only this fault owns the freshly allocated, still-unmapped page.
        swap::read_page(image.0, unsafe { &mut *(ptr as *mut [u8; FRAME_SIZE]) }).is_ok()
    });
    let va = VirtAddr::new(addr);
    let installed = loaded
        && vma::with_live_swap(pd, addr, |m| {
            if !m.pages.get(&addr).is_some_and(|v| Arc::ptr_eq(v, &image)) || vm::is_page_mapped(va)
            {
                return false;
            }
            if !vm::map_page(va, phys, 7) {
                return false;
            }
            // In user mode this waits for a fork. A system call cannot.
            // Look after mapping it: a fork that begins now copies the page.
            if vm::is_forking(pd) {
                m.returned.insert(addr, Arc::clone(&image));
            }
            m.pages.remove(&addr);
            true
        })
        .unwrap_or(false);
    if installed {
        scheduler::adjust_current_user_pages(1);
    } else {
        physical::free_frame(phys);
    }
    Some(installed || vm::is_page_mapped(va))
}
