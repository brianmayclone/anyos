//! Private x86 RAM for firmware, bootstrap messages and device page tables.
//! addr() is a CPU physical address. Only the driver owning the device's
//! DMA domain may publish it, after checking the device-specific mapping.
//! A CPU pointer, framebuffer aperture and GPU virtual address are distinct.
use crate::memory::{
    address::PhysAddr,
    physical::{self, FrameAllocPolicy},
    physmap, FRAME_SIZE,
};
use core::sync::atomic::{AtomicUsize, Ordering};

static OUTSTANDING: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn outstanding_pages() -> usize {
    OUTSTANDING.load(Ordering::Acquire)
}

/// A single contiguous, page-aligned run. Large scatter/gather images are
/// represented by multiple runs. A failed stage releases all unpublished
/// frames, including a partially built page table.
pub(crate) struct Pages {
    base: PhysAddr,
    count: usize,
    cpu: usize,
    pinned: bool,
}

impl Pages {
    pub fn new(count: usize, address_bits: u8) -> Option<Self> {
        if count == 0 || !(32..=64).contains(&address_bits) {
            return None;
        }
        let bytes = count.checked_mul(FRAME_SIZE)?;
        if bytes > isize::MAX as usize {
            return None;
        }
        let base = physical::alloc_contiguous_with(count, FrameAllocPolicy::Any)?;
        OUTSTANDING.fetch_add(count, Ordering::AcqRel);
        let mut pages = Self {
            base,
            count,
            cpu: 0,
            pinned: false,
        };
        let end = pages.addr().checked_add(bytes as u64)?;
        if pages.addr() == 0
            || (address_bits < 64 && end > 1u64 << address_bits)
            || end > physmap::limit()
        {
            return None;
        }
        let cpu = physmap::phys_to_virt(base)?;
        // The entire run belongs to us. Clear even tail bytes that a DMA
        // engine may fetch speculatively at the end of the last page.
        unsafe {
            core::ptr::write_bytes(cpu, 0, bytes);
        }
        pages.cpu = cpu as usize;
        Some(pages)
    }

    pub fn addr(&self) -> u64 {
        self.base.as_u64()
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        assert!(!self.pinned);
        unsafe { core::slice::from_raw_parts_mut(self.cpu as *mut u8, self.count * FRAME_SIZE) }
    }

    pub fn bytes(&self) -> &[u8] {
        assert!(!self.pinned);
        unsafe { core::slice::from_raw_parts(self.cpu as *const u8, self.count * FRAME_SIZE) }
    }

    /// Take any raw queue pointers first. From here on CPU access must
    /// obey the driver's synchronization rules. An ambiguous timeout never
    /// returns live DMA pages to the physical allocator.
    pub fn pin(&mut self) {
        self.pinned = true;
        unsafe {
            core::arch::asm!("mfence", options(nostack, preserves_flags));
        }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        if !self.pinned {
            for i in 0..self.count {
                physical::free_frame(PhysAddr::new(self.addr() + (i * FRAME_SIZE) as u64));
            }
            OUTSTANDING.fetch_sub(self.count, Ordering::AcqRel);
        }
    }
}
