//! Copy an address space for fork. Pages are shared until the first write.

use super::*;

pub fn clone_user_page_directory(parent: PhysAddr) -> Option<PhysAddr> {
    let child = create_user_page_directory()?;
    let Some(mut shm) = crate::ipc::shared_memory::ForkMappings::inherit(parent, child) else {
        destroy_user_page_directory(child);
        return None;
    };
    let unannounced = forking::attach(parent, child);
    let mut addr = 0;
    let mut complete = true;
    while addr < USER_END && complete {
        match locked(|| fork_page(parent, child, addr, &mut shm)) {
            Some(next) => addr = next,
            None => complete = false,
        }
    }
    if unannounced {
        forking::end(parent);
    }
    if !complete || !shm.complete() {
        destroy_user_page_directory(child);
        return None;
    }
    Some(child)
}

pub fn clone_user_page_directory_no_low_identity(parent: PhysAddr) -> Option<PhysAddr> {
    clone_user_page_directory(parent)
}

/// Share one page with the child. The entry of the parent is read-only on all
/// processors when this returns. Returns the next address.
pub(super) fn fork_page(
    parent: PhysAddr, child: PhysAddr, addr: u64, shm: &mut crate::ipc::shared_memory::ForkMappings,
) -> Option<u64> {
    let from = match slot(parent.as_u64(), addr) {
        Ok(slot) => slot,
        Err((_, shift)) => return Some(behind(addr, shift)),
    };
    // SAFETY: slot() found it in a live table, stable under the lock.
    let entry = unsafe { load_leaf(from) };
    let frame = entry & ADDR_MASK;
    if entry & PAGE_PRESENT == 0 || entry & PTE_PRIVATE_DEVICE != 0 {
        return Some(behind(addr, 12));
    }
    let to = slot_or_new(child.as_u64(), addr)?;
    let copy = if entry & PTE_BORROWED != 0 {
        if entry & PTE_SHARED != 0 && !shm.visit(addr, PhysAddr::new(frame)) {
            return None;
        }
        entry
    } else if entry & PTE_SHARED != 0 {
        // A private copy would silently break the exchange of data.
        if !cow_refcount_inc_for_fork(frame) {
            return None;
        }
        entry
    } else if entry & PTE_GUEST_RAM == 0 && entry & PAGE_USER != 0 && cow_refcount_inc_for_fork(frame) {
        let mut added = PTE_COW;
        if entry & (PAGE_WRITABLE | PTE_COW) == 0 {
            added |= PTE_COW_READONLY;
        }
        let shared = entry & !PAGE_WRITABLE | added;
        if !replace(from, addr, shared) {
            cow_refcount_release(frame);
            return None;
        }
        shared
    } else {
        let private = copy_private_frame(frame)?;
        let mut flags = entry & !(ADDR_MASK | PTE_COW | PTE_COW_READONLY | PTE_FILE_COW | PTE_GUEST_RAM | PTE_COW_SETTLING);
        if entry & (PTE_COW | PTE_COW_READONLY) == PTE_COW {
            flags |= PAGE_WRITABLE;
        }
        private.as_u64() | flags
    };
    // SAFETY: the child has never run.
    unsafe { store_leaf(to, copy) };
    Some(behind(addr, 12))
}
