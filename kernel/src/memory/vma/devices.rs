//! Program mappings that a driver fills page by page and may take back at any
//! time. The registry knows the address of every such page, also in forked
//! processes, so a driver only names the area and the offset inside it.

use super::{PhysAddr, Ranges, VMA_REGISTRY};
use crate::memory::{address::VirtAddr, virtual_mem};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};

/// One mmap call. All forks and fragments of the mapping share it.
pub(crate) struct Area {
    context: AtomicUsize,
    prot: u8,
    /// Makes the page at this offset present through `insert`. May sleep.
    fault: fn(usize, u64) -> bool,
    /// The last mapping is gone. Must not sleep.
    release: fn(usize),
}
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

impl Area {
    pub fn new(prot: u8, fault: fn(usize, u64) -> bool, release: fn(usize)) -> Arc<Self> {
        ACTIVE.fetch_add(1, Ordering::Release);
        Arc::new(Self { context: AtomicUsize::new(0), prot, fault, release })
    }
    /// Without a context the area is dropped silently.
    pub fn set_context(&self, context: usize) {
        self.context.store(context, Ordering::Release);
    }
}
impl Drop for Area {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
        let context = *self.context.get_mut();
        if context != 0 {
            (self.release)(context);
        }
    }
}

#[derive(Clone)]
pub(super) struct Mapping {
    /// Address of the area's first byte, even when that part is unmapped.
    base: u64,
    pub(super) ranges: Ranges,
    area: Arc<Area>,
}

/// The range has to be reserved for this process already.
pub(crate) fn attach(pd: PhysAddr, start: u64, end: u64, area: Arc<Area>) -> bool {
    let mut ranges = Ranges::default();
    if !ranges.insert(start, end) {
        return false;
    }
    let mut reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter_mut().find(|p| p.pd == pd) else { return false };
    if !proc.vmas.next(start).is_some_and(|(lo, hi)| lo <= start && end <= hi)
        || proc.devices.try_reserve(1).is_err()
    {
        return false;
    }
    proc.devices.push(Mapping { base: start, ranges, area });
    true
}

/// Take the range from its areas before the pages are removed, so that no
/// sibling thread can fault one in again. The caller drops the result when no
/// processor can use the pages any more.
pub(crate) fn detach(pd: PhysAddr, start: u64, end: u64) -> Vec<Arc<Area>> {
    if ACTIVE.load(Ordering::Acquire) == 0 {
        return Vec::new();
    }
    let mut reg = VMA_REGISTRY.lock();
    match reg.iter_mut().find(|p| p.pd == pd) {
        Some(proc) => remove(&mut proc.devices, start, end),
        None => Vec::new(),
    }
}
pub(super) fn remove(list: &mut Vec<Mapping>, start: u64, end: u64) -> Vec<Arc<Area>> {
    let mut retired = Vec::new();
    for i in (0..list.len()).rev() {
        list[i].ranges.remove(start, end);
        if list[i].ranges.0.is_empty() {
            retired.push(list.swap_remove(i).area);
        }
    }
    retired
}
pub(super) fn overlaps(list: &[Mapping], start: u64, end: u64) -> bool {
    list.iter().any(|m| m.ranges.next(start).is_some_and(|(lo, _)| lo < end))
}

/// None when no area covers the address.
pub(crate) fn fault(pd: PhysAddr, addr: u64) -> Option<bool> {
    if ACTIVE.load(Ordering::Acquire) == 0 {
        return None;
    }
    let (area, offset) = {
        let reg = VMA_REGISTRY.lock();
        let proc = reg.iter().find(|p| p.pd == pd)?;
        let m = proc.devices.iter().find(|m| m.ranges.contains(addr))?;
        if protection(proc, addr, &m.area) & 3 == 0 {
            return Some(false);
        }
        (m.area.clone(), (addr & !4095) - m.base)
    };
    if !crate::arch::hal::interrupts_enabled() {
        return Some(false); // the driver has to sleep
    }
    Some((area.fault)(area.context.load(Ordering::Acquire), offset))
}
fn protection(proc: &super::ProcessVmas, addr: u64, area: &Area) -> u8 {
    let regions = &proc.maps.regions;
    let i = regions.partition_point(|m| m.end <= addr);
    regions.get(i).filter(|m| m.start <= addr).map_or(area.prot, |m| m.prot) & area.prot
}

/// Put one page into the current process. Parts that were unmapped meanwhile
/// are skipped, which is no error for a driver that fills a whole buffer.
pub(crate) fn insert(area: *const Area, offset: u64, frame: PhysAddr, caching: u64) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return false };
    let reg = VMA_REGISTRY.lock();
    let Some(proc) = reg.iter().find(|p| p.pd == pd) else { return false };
    let Some(m) = proc.devices.iter().find(|m| Arc::as_ptr(&m.area) == area) else { return true };
    let Some(addr) = m.base.checked_add(offset).filter(|&a| m.ranges.contains(a)) else { return true };
    let write = protection(proc, addr, &m.area) & 2 != 0;
    virtual_mem::map_device_page(VirtAddr::new(addr), frame, write, caching)
}

/// Remove all pages of the area from all processes. The next access asks the
/// driver again. On return no processor has a translation left.
pub(crate) fn revoke(area: *const Area) {
    let mut removed = false;
    {
        let reg = VMA_REGISTRY.lock();
        for proc in reg.iter() {
            for m in proc.devices.iter().filter(|m| Arc::as_ptr(&m.area) == area) {
                for &(lo, hi) in &m.ranges.0 {
                    removed |= virtual_mem::clear_device_pages(proc.pd, lo, hi);
                }
            }
        }
    }
    if removed {
        crate::arch::x86::smp::flush_every_address_space();
    }
}
