//! Answers to VirtualQuery: the record a program gets, and what the page tables
//! say about a page of this or another program. Used by the queries in `mod.rs`.

#[cfg(target_arch = "x86_64")]
use super::{entry_protection, image_protection};

/// Private memory of a program, in contrast to MEM_MAPPED and MEM_IMAGE.
pub(super) const MEM_PRIVATE: u32 = 0x20000;

#[cfg(target_arch = "x86_64")]
pub(super) fn first_occupied(pd: crate::memory::address::PhysAddr, page: u64, end: u64) -> u64 {
    use crate::memory::virtual_mem::{first_occupied_user_page, foreign};
    if foreign::is_foreign(pd) {
        crate::memory::vma::with_space(pd, || foreign::first_occupied(pd, page, end)).unwrap_or(0)
    } else {
        first_occupied_user_page(page, end)
    }
}

/// Protection of an installed page of this or another program.
#[cfg(target_arch = "x86_64")]
pub(super) fn installed_protection(pd: crate::memory::address::PhysAddr, page: u64) -> u32 {
    use crate::memory::{virtual_mem::foreign, vma};
    if foreign::is_foreign(pd) {
        vma::with_space(pd, || entry_protection(foreign::entry(pd, page))).unwrap_or(0)
    } else {
        image_protection(page)
    }
}

/// Allocation, end, first and present protection, and kind of a region that
/// the program or its threads allocated.
pub(super) type Region = (u64, u64, u32, u32, u32);

/// Fill a MEMORY_BASIC_INFORMATION and return its size.
pub(super) fn write_region(out: u64, page: u64, (allocation, end, initial, protection, kind): Region) -> u64 {
    let mut info = [0; 48];
    info[..8].copy_from_slice(&page.to_le_bytes());
    info[8..16].copy_from_slice(&allocation.to_le_bytes());
    info[16..20].copy_from_slice(&initial.to_le_bytes());
    info[24..32].copy_from_slice(&(end - page).to_le_bytes());
    info[32..36].copy_from_slice(&(if protection != 0 { 0x1000u32 } else { 0x2000 }).to_le_bytes());
    info[36..40].copy_from_slice(&protection.to_le_bytes());
    info[40..44].copy_from_slice(&kind.to_le_bytes());
    if crate::syscall::handlers::helpers::copy_to_user_bytes(out, &info, 48) { 48 } else { 0 }
}
