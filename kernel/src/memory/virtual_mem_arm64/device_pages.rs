//! Memory of devices that a driver shows to programs and can take back.

use super::*;

pub(crate) fn is_private_device(pte: u64) -> bool {
    pte & PTE_PRIVATE_DEVICE != 0
}

/// Map one page of a driver, or find it there already.
pub(crate) fn map_device_page(virt: VirtAddr, phys: PhysAddr, write: bool, caching: u64) -> bool {
    let flags = PAGE_USER | PAGE_NX | PTE_BORROWED | PTE_PRIVATE_DEVICE | caching
        | if write { PAGE_WRITABLE } else { 0 };
    locked(|| {
        let old = read_pte(virt);
        if old & PAGE_PRESENT != 0 {
            return old & ADDR_MASK == phys.as_u64();
        }
        old == 0 && map_page_locked(virt, phys, flags)
    })
}

/// Remove the pages of a driver from any address space that the caller keeps
/// alive. Returns whether there were any.
pub(crate) fn clear_device_pages(pd: PhysAddr, start: u64, end: u64) -> bool {
    let mut removed = false;
    let mut addr = start;
    while addr < end {
        addr = locked(|| match slot(pd.as_u64(), addr) {
            Ok(slot) => {
                // SAFETY: slot() found it in a live table.
                if unsafe { load_leaf(slot) } & (PAGE_PRESENT | PTE_PRIVATE_DEVICE) == PAGE_PRESENT | PTE_PRIVATE_DEVICE {
                    replace(slot, addr, 0);
                    removed = true;
                }
                behind(addr, 12)
            }
            Err((_, shift)) => behind(addr, shift),
        });
    }
    removed
}
