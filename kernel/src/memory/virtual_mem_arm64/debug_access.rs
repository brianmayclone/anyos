//! Memory of another process for a debugger, through its page table entries.

use super::*;
pub(crate) use super::access::Access;

/// The same contract as on x86-64: within one page, without regard to its
/// protection. A page that is shared copy-on-write first becomes private.
pub(crate) fn access(pd: u64, addr: u64, data: &mut [u8], write: bool) -> Access {
    let offset = addr as usize % FRAME_SIZE;
    if addr >= USER_END || data.len() > FRAME_SIZE - offset {
        return Access::Denied;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !try_lock_page_tables() {
        crate::arch::hal::restore_interrupt_state(saved);
        return Access::Busy;
    }
    let (result, replaced) = access_locked(pd & ADDR_MASK, addr - offset as u64, offset, data, write);
    unlock_page_table_mutation(saved);
    release_user_frame(replaced);
    result
}

/// The second value is the entry whose frame was replaced, 0 for none.
fn access_locked(root: u64, page: u64, offset: usize, data: &mut [u8], write: bool) -> (Access, u64) {
    let mut entry = read_in(root, page);
    if entry & (PAGE_PRESENT | PAGE_USER) != PAGE_PRESENT | PAGE_USER {
        return (Access::Absent, 0);
    }
    let shared = crate::syscall::windows::arm64::shared_data::is_frame;
    if entry & PAGE_HUGE != 0 || entry & PTE_BORROWED != 0 && (write || !shared(entry & ADDR_MASK)) {
        return (Access::Denied, 0);
    }
    let mut replaced = 0;
    if write && entry & PAGE_WRITABLE == 0 {
        if entry & PTE_COW != 0 {
            let mut flags = entry & !(ADDR_MASK | PTE_COW | PTE_COW_READONLY | PTE_FILE_COW | PTE_COW_SETTLING);
            if entry & PTE_COW_READONLY == 0 {
                flags |= PAGE_WRITABLE;
            }
            let Some(copy) = copy_private_frame(entry & ADDR_MASK) else { return (Access::Denied, 0) };
            let new = copy.as_u64() | flags;
            if !slot(root, page).is_ok_and(|slot| replace(slot, page, new)) {
                physical::free_frame(copy);
                return (Access::Denied, 0);
            }
            (replaced, entry) = (entry, new);
        } else if entry & PTE_SHARED != 0 {
            return (Access::Denied, 0);
        }
    }
    let Some(frame) = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)) else {
        return (Access::Denied, replaced);
    };
    // SAFETY: the entry above maps the frame, and nothing can unmap it while
    // the page table lock is held.
    unsafe {
        let at = frame.add(offset);
        if write {
            core::ptr::copy_nonoverlapping(data.as_ptr(), at, data.len());
            if entry & PAGE_NX == 0 {
                mmu::sync_code(at, data.len());
            }
        } else {
            core::ptr::copy_nonoverlapping(at, data.as_mut_ptr(), data.len());
        }
    }
    (Access::Done, replaced)
}
