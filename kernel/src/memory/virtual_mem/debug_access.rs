//! Memory of another process for a debugger, through its page table entries.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Done,
    /// Nothing is mapped there right now.
    Absent,
    /// Device memory, or a page that other processes share.
    Denied,
    /// Another processor changes page tables. Release all locks and retry.
    Busy,
}

/// Read or write within one page of the address space `cr3`. Page protection
/// is ignored, so that breakpoints can go into program code. A page that is
/// shared copy-on-write first becomes private to this process.
///
/// The caller keeps the address space alive and calls `finish_cow_writes`
/// after a write, once it holds no locks.
pub(crate) fn access(cr3: u64, addr: u64, data: &mut [u8], write: bool) -> Access {
    let offset = (addr % FRAME_SIZE as u64) as usize;
    if addr >= 1 << 47 || data.len() > FRAME_SIZE - offset {
        return Access::Denied;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !try_lock_page_tables() {
        crate::arch::hal::restore_interrupt_state(saved);
        return Access::Busy;
    }
    let own = current_cr3();
    crate::arch::hal::switch_page_table(cr3);
    let result = access_locked(VirtAddr::new(addr - offset as u64), offset, data, write);
    crate::arch::hal::switch_page_table(own);
    unlock_page_table_mutation(saved);
    result
}

fn access_locked(page: VirtAddr, offset: usize, data: &mut [u8], write: bool) -> Access {
    let mut pte = read_pte(page);
    if pte & (PAGE_PRESENT | PAGE_USER) != PAGE_PRESENT | PAGE_USER {
        return Access::Absent;
    }
    let shared = crate::syscall::windows::shared_data::is_frame;
    if pte & PAGE_HUGE != 0 || pte & PTE_VRAM != 0 && (write || !shared(pte & ADDR_MASK)) {
        return Access::Denied;
    }
    if write && pte & PAGE_WRITABLE == 0 {
        if pte & PTE_COW != 0 {
            let mut flags = pte & !(ADDR_MASK | PTE_COW | PTE_COW_READONLY | PTE_FILE_COW | PTE_COW_SETTLING);
            if pte & PTE_COW_READONLY == 0 {
                flags |= PAGE_WRITABLE;
            }
            let Some(copy) = copy_private_frame(pte & ADDR_MASK) else { return Access::Denied };
            if install_private_frame_locked(page, pte, copy, flags, true).is_none() {
                return Access::Denied;
            }
            pte = read_pte(page);
        } else if pte & (PTE_SHARED | PTE_BORROWED) != 0 {
            return Access::Denied;
        }
    }
    let Some(frame) = physmap::phys_to_virt(PhysAddr::new(pte & ADDR_MASK)) else {
        return Access::Denied;
    };
    // The frame is mapped by the entry above, and nothing can unmap it while
    // the page table lock is held.
    unsafe {
        let at = frame.add(offset);
        if write {
            core::ptr::copy_nonoverlapping(data.as_ptr(), at, data.len());
        } else {
            core::ptr::copy_nonoverlapping(at, data.as_mut_ptr(), data.len());
        }
    }
    Access::Done
}
