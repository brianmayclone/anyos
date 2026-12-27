//! Address spaces of programs: create, switch flushes, release.

use super::*;

/// boot.S has already built the tables of the kernel.
pub fn init(_boot_info: &BootInfo) {}

pub fn page_nx_flag() -> u64 {
    PAGE_NX
}

/// The tables of the kernel.
pub fn kernel_cr3() -> u64 {
    mmu::read_ttbr1()
}

pub fn kernel_pml4_phys() -> u64 {
    kernel_cr3()
}

/// The tables of the current program.
pub fn current_cr3() -> u64 {
    mmu::read_ttbr0()
}

/// All programs share one ASID. A switch flushes instead.
pub fn enable_pcid() {}
pub fn allocate_pcid() -> u16 {
    0
}
pub fn current_pcid() -> u16 {
    0
}

pub(super) fn flush_every_address_space() {
    mmu::flush_tlb_all();
}

pub(crate) fn flush_user_translations() {
    mmu::flush_tlb_all();
}

/// Replaced frames are released at once here.
pub(crate) fn finish_cow_writes() {}

pub fn zero_frame(phys: PhysAddr) -> bool {
    let Some(ptr) = physmap::phys_to_virt(phys) else { return false };
    // SAFETY: a frame of RAM that belongs to the caller.
    unsafe { core::ptr::write_bytes(ptr, 0, FRAME_SIZE) };
    true
}

pub fn create_user_page_directory() -> Option<PhysAddr> {
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    zero_frame(frame);
    Some(frame)
}

/// ARM64 never shows low kernel memory to programs.
pub fn create_user_page_directory_no_low_identity() -> Option<PhysAddr> {
    create_user_page_directory()
}

/// Release an address space that no processor uses any more.
pub fn destroy_user_page_directory(pd: PhysAddr) {
    debug_assert_ne!(current_cr3() & ADDR_MASK, pd.as_u64());
    forking::end(pd);
    let mut batch = physical::FrameRelease::new();
    release_table(&mut batch, pd.as_u64(), 39);
    drop(batch);
    // Registry keys must be gone before the root can be reused.
    crate::ipc::shared_memory::cleanup_address_space(pd);
    crate::ipc::event_bus::space_ended(pd.as_u64());
    physical::free_frame(pd);
}

pub(super) fn release_table(batch: &mut physical::FrameRelease, phys: u64, shift: u32) {
    for i in 0..ENTRIES_PER_TABLE {
        // SAFETY: the address space is retired, only the caller sees it.
        let at = unsafe { table(phys).add(i) };
        if shift == 12 {
            if let Some(frame) = detach_user_frame(unsafe { load_leaf(at) }) {
                batch.push(frame);
            }
            continue;
        }
        let entry = unsafe { at.read_volatile() };
        if entry & TABLE == TABLE {
            release_table(batch, entry, shift - 9);
            batch.push(PhysAddr::new(entry & ADDR_MASK));
        }
    }
}
