// SPDX-License-Identifier: MIT
//! Host-visible destination for a completed two-plane image copy.
use super::{Error, Layout};
use crate::{session::memory_type_with_flags, Result};
use ash::vk;

pub(crate) struct Staging<'a> {
    device: &'a ash::Device,
    pub buffer: vk::Buffer,
    allocation: Option<vk::DeviceMemory>,
    coherent: bool,
    len: usize,
    retained: bool,
}

impl<'a> Staging<'a> {
    /// The caller must keep this object alive until all buffer use has finished.
    pub unsafe fn new(
        device: &'a ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        layout: &Layout,
    ) -> Result<Self> {
        let size = layout.len() as u64;
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::TRANSFER_DST)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buffer = device
            .create_buffer(&info, None)
            .map_err(|_| "readback buffer creation failed")?;
        let mut staging = Self {
            device,
            buffer,
            allocation: None,
            coherent: false,
            len: layout.len(),
            retained: false,
        };
        let r = device.get_buffer_memory_requirements(buffer);
        if r.size < size || !r.alignment.is_power_of_two() {
            return Err("invalid readback buffer requirements");
        }
        let kind = memory_type_with_flags(
            memory,
            r.memory_type_bits,
            r.size,
            vk::MemoryPropertyFlags::HOST_VISIBLE,
        )
        .ok_or("no host-visible readback memory")?;
        staging.coherent = memory.memory_types[kind as usize]
            .property_flags
            .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(buffer);
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(r.size)
            .memory_type_index(kind)
            .push_next(&mut dedicated);
        let block = device
            .allocate_memory(&info, None)
            .map_err(|_| "readback buffer allocation failed")?;
        staging.allocation = Some(block);
        device
            .bind_buffer_memory(buffer, block, 0)
            .map_err(|_| "readback buffer binding failed")?;
        staging.clear(0xa5)?;
        Ok(staging)
    }

    /// The caller must exclude all concurrent host and device access.
    pub(crate) unsafe fn clear(&self, value: u8) -> Result<()> {
        // Initialize even the cropped margins before the first transfer.
        // A failed or partial copy must never expose uninitialized bytes.
        let mapping = self.map()?;
        core::ptr::write_bytes(mapping.address, value, self.len);
        if !self.coherent {
            self.device
                .flush_mapped_memory_ranges(&[mapping.range()])
                .map_err(|_| "readback buffer flush failed")?;
        }
        Ok(())
    }

    /// The queue may still access this allocation. No further use is allowed.
    pub(crate) fn retain_until_exit(&mut self) {
        self.retained = true;
    }

    unsafe fn map(&self) -> Result<Mapping<'_>> {
        let block = self.allocation.ok_or("missing readback memory")?;
        let address = self
            .device
            .map_memory(block, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
            .map_err(|_| "readback buffer mapping failed")?;
        let mapping = Mapping {
            device: self.device,
            block,
            address: address.cast(),
        };
        if address.is_null() {
            return Err("missing readback mapping");
        }
        Ok(mapping)
    }

    /// The caller must wait for the full copy and its host-read barrier
    /// via a fence, then exclude concurrent mappings and device writes.
    pub unsafe fn compare(&self, layout: &Layout, reference: &[u8]) -> Result<usize> {
        if layout.len() != self.len {
            return Err("readback layout size mismatch");
        }
        self.read(|planes| {
            layout.compare(planes, reference).map_err(|e| match e {
                Error::PlaneSize => "readback plane size mismatch",
                Error::ReferenceSize => "readback reference size mismatch",
                Error::Mismatch { .. } => "readback pixel mismatch",
            })
        })
    }

    /// Same synchronization requirements as compare. The slice may only
    /// be used while this private allocation is mapped.
    pub(crate) unsafe fn read<T>(&self, consume: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
        let mapping = self.map()?;
        if !self.coherent {
            self.device
                .invalidate_mapped_memory_ranges(&[mapping.range()])
                .map_err(|_| "readback buffer invalidation failed")?;
        }
        // Exclude allocation padding, which was never part of the transfer.
        let planes = core::slice::from_raw_parts(mapping.address, self.len);
        consume(planes)
    }
}

struct Mapping<'a> {
    device: &'a ash::Device,
    block: vk::DeviceMemory,
    address: *mut u8,
}

impl Mapping<'_> {
    // The whole private allocation covers the final non-coherent atom.
    fn range(&self) -> vk::MappedMemoryRange<'_> {
        vk::MappedMemoryRange::default()
            .memory(self.block)
            .size(vk::WHOLE_SIZE)
    }
}

impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        unsafe { self.device.unmap_memory(self.block) }
    }
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        if self.retained {
            return;
        }
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            if let Some(block) = self.allocation {
                self.device.free_memory(block, None);
            }
        }
    }
}
