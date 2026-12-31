//! Coherent x86 Ethernet DMA rings with one page per packet. Devices use
//! physical addresses unless an IOVA window is installed. CPUs always use
//! the kernel physmap, including in an IRQ arriving under an LXE/WXE
//! address space with no identity map.

use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical::{self, FrameAllocPolicy},
    physmap, FRAME_SIZE,
};
use alloc::vec::Vec;
use core::marker::PhantomData;

struct Page {
    dma: PhysAddr,
    cpu: VirtAddr,
}

impl Page {
    fn allocate(policy: FrameAllocPolicy) -> Option<Self> {
        let dma = physical::alloc_frame_with(policy)?;
        let Some(ptr) = physmap::phys_to_virt(dma) else {
            physical::free_frame(dma);
            return None;
        };
        // Do not publish uninitialised descriptors or expose old page data.
        unsafe { ptr.write_bytes(0, FRAME_SIZE) };
        Some(Self {
            dma,
            cpu: VirtAddr::new(ptr as u64),
        })
    }
}

// Probe failures release every page allocated so far. Once the device is
// armed, its static driver state owns the rings for the device's lifetime.
// Do not replace such a state without first quiescing its hardware.
impl Drop for Page {
    fn drop(&mut self) {
        physical::free_frame(self.dma);
    }
}

/// Pages in a row, for rings that do not fit into one
pub(super) struct Area {
    dma: PhysAddr,
    cpu: u64,
    pages: usize,
}

impl Area {
    pub fn allocate(pages: usize) -> Option<Self> {
        let dma = physical::alloc_contiguous_with(pages, FrameAllocPolicy::Any)?;
        let area = Self {
            dma,
            cpu: physmap::phys_to_virt(dma).map_or(0, |p| p as u64),
            pages,
        };
        if area.cpu == 0 {
            return None;
        }
        unsafe { (area.cpu as *mut u8).write_bytes(0, pages * FRAME_SIZE) };
        Some(area)
    }

    pub fn dma(&self) -> u64 {
        self.dma.as_u64()
    }

    pub fn word(&self, offset: usize) -> *mut u32 {
        assert!(offset % 4 == 0 && offset < self.pages * FRAME_SIZE);
        (self.cpu + offset as u64) as *mut u32
    }
}

impl Drop for Area {
    fn drop(&mut self) {
        for i in 0..self.pages {
            physical::free_frame(PhysAddr::new(self.dma.as_u64() + (i * FRAME_SIZE) as u64));
        }
    }
}

pub(super) struct Ring<D, const N: usize> {
    descriptors: Page,
    buffers: Vec<Page>,
    descriptor: PhantomData<D>,
    iova: Option<u64>,
}

impl<D, const N: usize> Ring<D, N> {
    pub fn allocate() -> Option<Self> {
        Self::allocate_with(FrameAllocPolicy::Any)
    }

    pub fn allocate_with(policy: FrameAllocPolicy) -> Option<Self> {
        const {
            assert!(N != 0 && core::mem::size_of::<D>() * N <= FRAME_SIZE);
        }
        let descriptors = Page::allocate(policy)?;
        let mut buffers = Vec::new();
        buffers.try_reserve_exact(N).ok()?;
        for _ in 0..N {
            buffers.push(Page::allocate(policy)?);
        }
        Some(Self {
            descriptors,
            buffers,
            descriptor: PhantomData,
            iova: None,
        })
    }

    pub fn dma_base(&self) -> u64 {
        self.iova.unwrap_or(self.descriptors.dma.as_u64())
    }

    pub fn buffer_address(&self, index: usize) -> u64 {
        match self.iova {
            Some(base) => base + ((index + 1) * FRAME_SIZE) as u64,
            None => self.buffers[index].dma.as_u64(),
        }
    }

    /// Install only after the hardware has acknowledged an ordered mapping
    /// of the descriptor page followed by each packet page.
    pub fn set_iova(&mut self, base: u64) {
        self.iova = Some(base);
    }

    pub fn buffer_ptr(&self, index: usize) -> *mut u8 {
        self.buffers[index].cpu.as_u64() as *mut u8
    }

    pub fn descriptor(&self, index: usize) -> *mut D {
        debug_assert!(index < N);
        (self.descriptors.cpu.as_u64() as *mut D).wrapping_add(index)
    }

    /// The caller has observed device completion before reading the buffer.
    pub unsafe fn receive(&self, index: usize, len: usize, out: &mut Vec<Vec<u8>>) {
        if len == 0 || len > FRAME_SIZE || out.try_reserve(1).is_err() {
            return;
        }
        let mut frame = Vec::new();
        if frame.try_reserve_exact(len).is_err() {
            return;
        }
        let source = self.buffers[index].cpu.as_u64() as *const u8;
        core::ptr::copy_nonoverlapping(source, frame.as_mut_ptr(), len);
        frame.set_len(len);
        out.push(frame);
    }

    /// The caller owns this slot until it publishes the descriptor.
    pub unsafe fn transmit(&mut self, index: usize, data: &[u8]) {
        assert!(data.len() <= FRAME_SIZE);
        let target = self.buffers[index].cpu.as_u64() as *mut u8;
        core::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
    }
}
