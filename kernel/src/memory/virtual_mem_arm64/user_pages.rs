//! Pages of the current program: count, share and exchange them.

use super::*;

/// Number of pages present in a range of the current program.
pub(crate) fn current_resident_pages(mut addr: u64, end: u64) -> u64 {
    let end = end.min(USER_END);
    let mut pages = 0;
    while addr < end {
        addr = locked(|| match slot(root(addr), addr) {
            Ok(slot) => {
                // SAFETY: slot() found it in a live table.
                let entry = unsafe { load_leaf(slot) };
                pages += u64::from(
                    entry & (PAGE_PRESENT | PTE_PRIVATE_DEVICE) == PAGE_PRESENT
                        && entry & (PAGE_USER | PTE_USER_NONE) != 0,
                );
                behind(addr, 12)
            }
            Err((_, shift)) => behind(addr, shift),
        });
    }
    pages
}

/// The first page at or after an address that has any entry.
pub(crate) fn first_occupied_user_page(mut addr: u64, limit: u64) -> u64 {
    let limit = limit.min(USER_END);
    while addr < limit {
        let next = locked(|| match slot(root(addr), addr) {
            // SAFETY: slot() found it in a live table.
            Ok(slot) => (unsafe { slot.read_volatile() } == 0).then(|| behind(addr, 12)),
            Err((entry, shift)) => (entry == 0).then(|| behind(addr, shift)),
        });
        let Some(next) = next else { return addr };
        addr = next.min(limit);
    }
    addr
}

pub(super) fn own_shared_page(entry: u64) -> bool {
    let required = PAGE_PRESENT | PAGE_USER | PTE_SHARED;
    entry & (required | PTE_BORROWED | PTE_COW) == required
}

/// Take a reference to the frame of a shared page.
pub(crate) fn retain_shared_page(virt: VirtAddr) -> Option<PhysAddr> {
    locked(|| {
        let entry = read_pte(virt);
        let frame = PhysAddr::new(entry & ADDR_MASK);
        (own_shared_page(entry) && retain_shared_frame(frame)).then_some(frame)
    })
}

/// Use another frame for a shared page. Returns the one that was there.
pub(crate) fn exchange_shared_page(virt: VirtAddr, frame: PhysAddr) -> Option<PhysAddr> {
    locked(|| {
        let entry = read_pte(virt);
        let old = PhysAddr::new(entry & ADDR_MASK);
        if !own_shared_page(entry) || old == frame || !retain_shared_frame(frame) {
            return None;
        }
        write_leaf_pte(virt, entry & !ADDR_MASK | frame.as_u64()).then_some(old)
    })
}

/// Repeat bytes that are on the disk already in a page of the same file.
pub(in crate::memory) fn mirror_shared_page(addr: u64, data: &[u8]) {
    let offset = (addr & 4095) as usize;
    if data.len() > FRAME_SIZE - offset {
        return;
    }
    locked(|| {
        let entry = read_pte(VirtAddr::new(addr));
        if own_shared_page(entry) {
            if let Some(ptr) = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)) {
                // SAFETY: inside one frame that stays mapped under the lock.
                unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), ptr.add(offset), data.len()) };
            }
        }
    })
}

pub(crate) fn exchange_readonly_pages(src: u64, dst: u64, len: u64) -> bool {
    if !(4096..=65536).contains(&len) || (src | dst | len) & 4095 != 0 || src.abs_diff(dst) < len
        || src > USER_END - len || dst > USER_END - len
    {
        return false;
    }
    locked(|| {
        let required = PAGE_PRESENT | PAGE_USER | PAGE_NX;
        let forbidden = PAGE_WRITABLE | PAGE_HUGE | PTE_SHARED | PTE_BORROWED | PTE_GUEST_RAM;
        let usable = |page| read_pte(VirtAddr::new(page)) & (required | forbidden) == required;
        if !(0..len).step_by(4096).all(|at| usable(src + at) && usable(dst + at)) {
            return false;
        }
        for at in (0..len).step_by(4096) {
            let (a, b) = (VirtAddr::new(src + at), VirtAddr::new(dst + at));
            let (old, new) = (read_pte(a), read_pte(b));
            write_leaf_pte(a, new);
            write_leaf_pte(b, old);
        }
        true
    })
}
