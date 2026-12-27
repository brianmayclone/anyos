//! Map, look up and remove pages.

use super::*;

pub fn map_page(virt: VirtAddr, phys: PhysAddr, flags: u64) -> bool {
    let addr = virt.as_u64();
    if KERNEL_RAM.contains(&addr) {
        // The block of boot.S maps this address for ever. Nobody else may
        // get the frame behind it.
        physical::reserve_frame(PhysAddr::new(addr - PHYS_TO_VIRT_OFFSET));
        return true;
    }
    locked(|| map_locked(root(addr), addr, phys, flags))
}

/// Map a page of the current program, for code that holds the lock.
pub(super) fn map_page_locked(virt: VirtAddr, phys: PhysAddr, flags: u64) -> bool {
    map_locked(root(virt.as_u64()), virt.as_u64(), phys, flags)
}

pub(super) fn map_locked(root: u64, addr: u64, phys: PhysAddr, flags: u64) -> bool {
    slot_or_new(root, addr).is_some_and(|slot| replace(slot, addr, phys.as_u64() | flags | PAGE_PRESENT))
}

pub fn map_page_in_pd(pd: PhysAddr, virt: VirtAddr, phys: PhysAddr, flags: u64) -> bool {
    locked(|| map_locked(pd.as_u64(), virt.as_u64(), phys, flags))
}

pub fn unmap_page(virt: VirtAddr) {
    take_page(virt);
}

pub fn unmap_page_in_pd(pd: PhysAddr, virt: VirtAddr) {
    locked(|| take_locked(pd.as_u64(), virt.as_u64()));
}

/// Remove a page and return its entry.
pub fn take_page(virt: VirtAddr) -> u64 {
    take_page_and_next(virt).0
}

/// The same, with the next address that may have a page.
pub(crate) fn take_page_and_next(virt: VirtAddr) -> (u64, u64) {
    locked(|| take_locked(root(virt.as_u64()), virt.as_u64()))
}

pub(super) fn take_locked(root: u64, addr: u64) -> (u64, u64) {
    match slot(root, addr) {
        Ok(slot) => {
            // SAFETY: slot() found it in a live table.
            let old = unsafe { load_leaf(slot) };
            replace(slot, addr, 0);
            (old, behind(addr, 12))
        }
        Err((_, shift)) => (0, behind(addr, shift)),
    }
}

/// Remove a private page. None, and nothing changed, for any other page.
pub(in crate::memory) fn take_private_page(virt: VirtAddr) -> Option<u64> {
    locked(|| {
        let entry = read_pte(virt);
        let private = entry & PAGE_PRESENT == 0
            || (entry & (PAGE_USER | PTE_USER_NONE) != 0 && entry & (PTE_SHARED | PTE_BORROWED) == 0);
        private.then(|| take_locked(root(virt.as_u64()), virt.as_u64()).0)
    })
}

pub fn map_pages_range_in_pd(
    pd: PhysAddr, start: VirtAddr, count: u64, flags: u64, zero: bool,
) -> Result<u32, &'static str> {
    map_range_in_pd(pd, start, count, flags, zero, false)
}

/// Keeps pages that are already there and counts only the new ones.
pub(crate) fn map_elf_pages_in_pd(pd: PhysAddr, start: VirtAddr, count: u64, flags: u64) -> Result<u32, &'static str> {
    map_range_in_pd(pd, start, count, flags, true, true)
}

pub(super) fn map_range_in_pd(
    pd: PhysAddr, start: VirtAddr, count: u64, flags: u64, zero: bool, keep: bool,
) -> Result<u32, &'static str> {
    let mut frames = physical::UserFrames::new(count);
    let mut mapped = 0;
    for i in 0..count {
        let virt = VirtAddr::new(start.as_u64() + i * FRAME_SIZE as u64);
        if keep && is_mapped_in_pd(pd, virt) {
            continue;
        }
        let frame = frames.take().ok_or("Failed to allocate frame for page range")?;
        if (zero && !zero_frame(frame)) || !map_page_in_pd(pd, virt, frame, flags) {
            physical::free_frame(frame);
            return Err("Failed to map page range");
        }
        mapped += 1;
    }
    Ok(mapped)
}

pub fn is_page_mapped(virt: VirtAddr) -> bool {
    read_pte(virt) & PAGE_PRESENT != 0
}

pub fn is_mapped_in_pd(pd: PhysAddr, virt: VirtAddr) -> bool {
    read_in(pd.as_u64(), virt.as_u64()) & PAGE_PRESENT != 0
}

/// Whether any of `count` pages is mapped in a live address space.
pub(crate) fn any_mapped_in_pd(pd: PhysAddr, start: u64, count: u64) -> bool {
    let end = start.saturating_add(count.saturating_mul(FRAME_SIZE as u64));
    let mut addr = start;
    while addr < end {
        // None if there is a page.
        let next = readers::reading(|| match slot(pd.as_u64(), addr) {
            // SAFETY: slot() found it in a live table.
            Ok(slot) if unsafe { load_leaf(slot) } & PAGE_PRESENT != 0 => None,
            Ok(_) => Some(behind(addr, 12)),
            Err((entry, _)) if entry & 1 != 0 => None,
            Err((_, shift)) => Some(behind(addr, shift)),
        });
        let Some(next) = next else { return true };
        addr = next;
    }
    false
}

/// The physical address, unless a device window may change its owner.
pub fn virt_to_phys(virt: VirtAddr) -> Option<u64> {
    let entry = read_pte(virt);
    (entry & (PAGE_PRESENT | PTE_PRIVATE_DEVICE) == PAGE_PRESENT)
        .then_some(entry & ADDR_MASK | virt.as_u64() & (FRAME_SIZE as u64 - 1))
}

pub fn set_page_flags_in_pd(pd: PhysAddr, virt: VirtAddr, flags: u64) -> bool {
    set_range_flags_in_pd(pd, virt, 1, flags)
}

/// Change the rights of pages while a program is loaded.
pub(crate) fn set_range_flags_in_pd(pd: PhysAddr, start: VirtAddr, count: u64, flags: u64) -> bool {
    (0..count).all(|i| {
        let addr = start.as_u64() + i * FRAME_SIZE as u64;
        locked(|| {
            let Ok(slot) = slot(pd.as_u64(), addr) else { return false };
            // SAFETY: slot() found it in a live table.
            let old = unsafe { load_leaf(slot) };
            // A shared page stays shared. Its first write makes a copy.
            let flags = if old & PTE_COW == 0 {
                flags
            } else {
                flags & !PAGE_WRITABLE | old & PTE_FILE_COW | PTE_COW
                    | if flags & PAGE_WRITABLE == 0 { PTE_COW_READONLY } else { 0 }
            };
            old & PAGE_PRESENT != 0 && replace(slot, addr, old & ADDR_MASK | flags | PAGE_PRESENT)
        })
    })
}

/// The next access to this page is a fault that shows a stack overflow. Pages
/// inside the blocks of boot.S cannot be guarded.
pub fn set_guard_page(virt: VirtAddr) {
    locked(|| {
        let entry = read_pte(virt);
        if entry & (PAGE_PRESENT | PAGE_HUGE) == PAGE_PRESENT {
            write_leaf_pte(virt, entry & !PAGE_PRESENT | PTE_GUARD);
        }
    })
}

pub fn restore_guard_page(virt: VirtAddr) {
    locked(|| {
        let entry = read_pte(virt);
        if entry & (PAGE_PRESENT | PTE_GUARD) == PTE_GUARD {
            write_leaf_pte(virt, (entry | PAGE_PRESENT | PAGE_WRITABLE) & !PTE_GUARD);
        }
    })
}
