//! Pages that appear with the first access of a program.

use super::*;
use crate::memory::vma;

/// Resolve a fault in a live mapping. Swap and files are read before any lock
/// of the page tables, and an existing page is never replaced.
pub fn handle_user_mmap_demand_page(vaddr: u64) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return false };
    let page = vaddr & !(FRAME_SIZE as u64 - 1);
    if let Some(present) = vma::devices::fault(pd, page) {
        return present;
    }
    if let Some(restored) = crate::memory::pager::restore(pd, page) {
        return restored;
    }
    if let Some(loaded) = vma::lazy_files::fault(pd, page) {
        return loaded;
    }
    let result = vma::with_live_mmap(pd, vaddr, install_at(vaddr, demand_page));
    if result == Some(true) {
        crate::task::scheduler::adjust_current_user_pages(1);
    }
    result.is_some()
}

/// The kernel uses memory of a program that it has checked, and another thread
/// gives the page back meanwhile. The page is not counted, since that needs
/// the lock of the scheduler.
pub(crate) fn handle_returned_page(addr: u64, patient: bool) -> bool {
    if addr >= USER_END {
        return false;
    }
    let pd = PhysAddr::new(current_cr3() & ADDR_MASK);
    vma::with_returned_page(pd, addr, patient, install_at(addr, demand_page)).is_some()
}

/// The same for another process. `Some(true)` if this added a page to it.
pub(crate) fn demand_foreign_page(pd: PhysAddr, addr: u64) -> Option<bool> {
    let install = |page, flags, shared| foreign::demand(pd, page, flags, shared);
    vma::with_live_mmap(pd, addr, install_at(addr, install))
}

/// Without a known access the page allows all. PROT_NONE never gets a page.
fn install_at(
    addr: u64, install: impl FnOnce(VirtAddr, u64, Option<PhysAddr>) -> Option<bool>,
) -> impl FnOnce(Option<u8>, Option<PhysAddr>) -> Option<bool> {
    let page = VirtAddr::new(addr & !(FRAME_SIZE as u64 - 1));
    move |protection, shared| {
        let prot = protection.unwrap_or(7) & 7;
        if prot == 0 {
            return None;
        }
        let write = if prot & 2 != 0 { PAGE_WRITABLE } else { 0 };
        let code = if prot & 4 == 0 { PAGE_NX } else { 0 };
        install(page, PAGE_USER | write | code, shared)
    }
}
