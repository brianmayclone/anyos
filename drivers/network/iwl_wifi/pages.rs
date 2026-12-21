//! Contiguous pages for staging. Physical addresses may be submitted
//! only after verifying an untranslated DMA domain for this function.
use super::staging::Block;
use crate::memory::{address::PhysAddr, physical, physmap, FRAME_SIZE};

pub(super) struct Pages {
    base: PhysAddr,
    pages: usize,
    ptr: *mut u8,
}

impl Pages {
    pub(super) fn allocate(pages: usize) -> Option<Self> {
        let base = physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::Any)?;
        let mut run = Self {
            base,
            pages,
            ptr: core::ptr::null_mut(),
        };
        let last = base.as_u64().checked_add((pages * FRAME_SIZE - 1) as u64)?;
        physmap::phys_to_virt(PhysAddr::new(last))?;
        run.ptr = physmap::phys_to_virt(base)?;
        // Initialize before exposing the run as a Rust byte slice.
        unsafe {
            run.ptr.write_bytes(0, pages * FRAME_SIZE);
        }
        Some(run)
    }
}

impl Block for Pages {
    fn address(&self) -> u64 {
        self.base.as_u64()
    }

    fn bytes(&mut self) -> &mut [u8] {
        // The entire run is in the linear physmap and privately owned.
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.pages * FRAME_SIZE) }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        for page in 0..self.pages {
            physical::free_frame(PhysAddr::new(
                self.base.as_u64() + (page * FRAME_SIZE) as u64,
            ));
        }
    }
}
