// SPDX-License-Identifier: MIT
//! Address windows for driver images and contiguous memory for DMA.
use super::image::Image;
use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, physmap, virtual_mem, FRAME_SIZE,
};
use crate::sync::spinlock::Spinlock;
use alloc::string::String;

/// Kernel images of Windows live in this part of the address space too.
const BASE: u64 = 0xffff_f800_0000_0000;
const END: u64 = BASE + (1 << 30);
/// Read-only page with clocks and version numbers at a fixed address.
const SHARED: u64 = 0xffff_f780_0000_0000;
static NEXT: Spinlock<u64> = Spinlock::new(BASE + 0x1000);

pub(super) fn in_image(address: u64) -> bool {
    (BASE..END).contains(&address)
}

fn map(at: u64, flags: u64) -> Option<*mut u8> {
    let frame = physical::alloc_frame()?;
    let Some(p) = physmap::phys_to_virt(frame) else {
        physical::free_frame(frame);
        return None;
    };
    unsafe { p.write_bytes(0, FRAME_SIZE) };
    if !virtual_mem::map_page(VirtAddr::new(at), frame, flags) {
        physical::free_frame(frame);
        return None;
    }
    Some(p)
}

/// Runs before the first process exists. Address spaces copy the top level
/// of the kernel half once, so both windows have to be present by then.
pub(super) fn prepare() -> bool {
    let nx = virtual_mem::page_nx_flag();
    let Some(shared) = map(SHARED, nx) else { return false };
    unsafe {
        // Version of Windows 11 24H2, the generation the drivers target.
        shared.add(0x260).cast::<u32>().write(26100);
        shared.add(0x26c).cast::<u32>().write(10);
        shared.add(0x270).cast::<u32>().write(0);
    }
    map(BASE, nx).is_some()
}

/// Driver threads run without the low memory that the kernel sees one to
/// one. A null pointer in a driver then faults instead of changing it.
pub(super) fn leave_low_memory() -> bool {
    static VIEW: Spinlock<Option<PhysAddr>> = Spinlock::new(None);
    let view = {
        let mut view = VIEW.lock();
        if view.is_none() {
            *view = virtual_mem::create_user_page_directory_no_low_identity();
        }
        *view
    };
    view.map(crate::task::scheduler::set_kernel_thread_page_table).is_some()
}

pub(super) fn reserve(bytes: usize) -> Option<u64> {
    let mut next = NEXT.lock();
    let at = *next;
    // One unmapped page separates images.
    let end = at.checked_add(bytes as u64 + FRAME_SIZE as u64)?;
    if end > END {
        return None;
    }
    *next = end;
    Some(at)
}

/// Pages stay for the lifetime of the system: a driver has no safe unload
/// while an interrupt or a thread may still execute its code.
pub(super) fn install(image: &Image, base: u64) -> Result<(), String> {
    let nx = virtual_mem::page_nx_flag();
    for (i, page) in image.bytes.chunks_exact(FRAME_SIZE).enumerate() {
        let at = i * FRAME_SIZE;
        let section = image.sections.iter().find(|s| (s.start..s.end).contains(&at));
        let flags = match section {
            None => nx,
            Some(s) => (if s.execute { 0 } else { nx }) | (u64::from(s.write) << 1),
        };
        let target = map(base + at as u64, flags).ok_or("no memory for the driver image")?;
        unsafe { target.copy_from_nonoverlapping(page.as_ptr(), FRAME_SIZE) };
    }
    Ok(())
}

pub(super) fn physical(address: u64) -> Option<u64> {
    let offset = address.wrapping_sub(physmap::PHYSMAP_BASE);
    if offset < 1 << 46 {
        return Some(offset);
    }
    virtual_mem::virt_to_phys(VirtAddr::new(address))
}

/// Physically contiguous, cleared, and never moved.
pub(super) struct Run {
    pub(super) ptr: *mut u8,
    pub(super) bytes: usize,
}
unsafe impl Send for Run {}
impl Run {
    pub(super) fn new(bytes: usize) -> Option<Self> {
        let pages = bytes.div_ceil(FRAME_SIZE).max(1);
        let base = physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::Any)?;
        let last = PhysAddr::new(base.as_u64() + (pages * FRAME_SIZE) as u64 - 1);
        let run = physmap::phys_to_virt(last).and_then(|_| physmap::phys_to_virt(base));
        let Some(ptr) = run else {
            for i in 0..pages {
                physical::free_frame(PhysAddr::new(base.as_u64() + (i * FRAME_SIZE) as u64));
            }
            return None;
        };
        unsafe { ptr.write_bytes(0, pages * FRAME_SIZE) };
        Some(Self { ptr, bytes: pages * FRAME_SIZE })
    }
    pub(super) fn physical(&self) -> u64 {
        physical(self.ptr as u64).unwrap_or(0)
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        let base = self.physical();
        for i in 0..self.bytes / FRAME_SIZE {
            physical::free_frame(PhysAddr::new(base + (i * FRAME_SIZE) as u64));
        }
    }
}
