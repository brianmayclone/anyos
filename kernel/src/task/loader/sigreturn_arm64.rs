//! Code to which a signal handler of a Linux program returns.

use super::SIGRETURN_TRAMPOLINE_ADDR;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::virtual_mem::{self, PAGE_USER};
use crate::memory::{physical, physmap};

/// `mov x8, #139` (rt_sigreturn) and `svc #0`. Unwinders look for exactly
/// these two instructions.
const CODE: [u32; 2] = [0xd280_1168, 0xd400_0001];

/// Returns the number of new pages.
pub(super) fn map(pd: PhysAddr) -> Result<u32, &'static str> {
    const NO_MEMORY: &str = "no memory for the return from signals";
    let frame = physical::alloc_frame().ok_or(NO_MEMORY)?;
    virtual_mem::zero_frame(frame);
    let page = physmap::phys_to_virt(frame).ok_or(NO_MEMORY)?;
    // SAFETY: a fresh frame of RAM.
    unsafe { page.cast::<[u32; 2]>().write_volatile(CODE) };
    crate::arch::arm64::mmu::sync_code(page.cast(), 4096);
    if !virtual_mem::map_page_in_pd(pd, VirtAddr::new(SIGRETURN_TRAMPOLINE_ADDR), frame, PAGE_USER) {
        physical::free_frame(frame);
        return Err(NO_MEMORY);
    }
    Ok(1)
}
