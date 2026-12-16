//! Coherent x86 Ethernet DMA rings with one page per packet. Devices use
//! physical addresses. CPUs must always use the kernel physmap, including
//! in an IRQ arriving under an LXE/WXE address space with no identity map.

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
    fn allocate() -> Option<Self> {
        // These controllers have 64-bit descriptor and ring addresses.
        let dma = physical::alloc_frame_with(FrameAllocPolicy::Any)?;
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

pub(super) struct Ring<D, const N: usize> {
    descriptors: Page,
    buffers: Vec<Page>,
    descriptor: PhantomData<D>,
}

impl<D, const N: usize> Ring<D, N> {
    pub fn allocate() -> Option<Self> {
        const {
            assert!(N != 0 && core::mem::size_of::<D>() * N <= FRAME_SIZE);
        }
        let descriptors = Page::allocate()?;
        let mut buffers = Vec::new();
        buffers.try_reserve_exact(N).ok()?;
        for _ in 0..N {
            buffers.push(Page::allocate()?);
        }
        Some(Self {
            descriptors,
            buffers,
            descriptor: PhantomData,
        })
    }

    pub fn dma_base(&self) -> u64 {
        self.descriptors.dma.as_u64()
    }

    pub fn buffer_address(&self, index: usize) -> u64 {
        self.buffers[index].dma.as_u64()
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
