// SPDX-License-Identifier: MIT
//! Reusable host upload at offset zero. No command submission.
use super::{packet::Packet, session::memory_type_with_flags, Result};
use ash::vk;

pub(super) struct Input<'a> {
    device: &'a ash::Device,
    pub(super) buffer: vk::Buffer,
    allocation: Option<vk::DeviceMemory>,
    capacity: u64,
    coherent: bool,
}

impl<'a> Input<'a> {
    /// The caller has already checked the packet against this profile's
    /// size alignment. A dedicated buffer starts at offset zero.
    pub unsafe fn upload(
        device: &'a ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        profile: &vk::VideoProfileInfoKHR<'_>,
        packet: &Packet,
    ) -> Result<Self> {
        let input = Self::allocate(device, memory, profile, packet.bytes.len() as u64)?;
        input.write(packet)?;
        Ok(input)
    }

    /// Allocate a dedicated source buffer for aligned packets up to `size` bytes.
    ///
    /// # Safety
    /// Supply matching device memory properties and a supported video profile.
    /// Keep the device live and complete all queued use before dropping the buffer.
    pub unsafe fn allocate(
        device: &'a ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        profile: &vk::VideoProfileInfoKHR<'_>,
        size: u64,
    ) -> Result<Self> {
        if size == 0 {
            return Err("empty decode buffer");
        }
        let mut list =
            vk::VideoProfileListInfoKHR::default().profiles(core::slice::from_ref(profile));
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .push_next(&mut list);
        let buffer = device
            .create_buffer(&info, None)
            .map_err(|_| "decode buffer creation failed")?;
        let mut input = Self {
            device,
            buffer,
            allocation: None,
            capacity: size,
            coherent: false,
        };
        let r = device.get_buffer_memory_requirements(buffer);
        if r.size < size || !r.alignment.is_power_of_two() {
            return Err("invalid decode buffer requirements");
        }
        let kind = memory_type_with_flags(
            memory,
            r.memory_type_bits,
            r.size,
            vk::MemoryPropertyFlags::HOST_VISIBLE,
        )
        .ok_or("no host-visible decode memory")?;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(buffer);
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(r.size)
            .memory_type_index(kind)
            .push_next(&mut dedicated);
        let block = device
            .allocate_memory(&info, None)
            .map_err(|_| "decode buffer allocation failed")?;
        input.allocation = Some(block);
        device
            .bind_buffer_memory(buffer, block, 0)
            .map_err(|_| "decode buffer binding failed")?;

        input.coherent = memory.memory_types[kind as usize]
            .property_flags
            .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
        Ok(input)
    }

    /// Replace the range starting at zero, including the packet's alignment padding.
    ///
    /// # Safety
    /// Wait for prior GPU reads and exclude concurrent access to this allocation.
    /// Submit only the aligned packet length after a successful write. Bytes
    /// beyond this length can belong to a previous, larger packet.
    pub unsafe fn write(&self, packet: &Packet) -> Result<()> {
        if packet.bytes.is_empty() || packet.bytes.len() as u64 > self.capacity {
            return Err("invalid decode packet size");
        }
        let block = self.allocation.ok_or("missing decode buffer memory")?;
        let device = self.device;
        let address = device
            .map_memory(block, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
            .map_err(|_| "decode buffer mapping failed")?;
        if address.is_null() {
            device.unmap_memory(block);
            return Err("missing decode buffer mapping");
        }
        core::ptr::copy_nonoverlapping(packet.bytes.as_ptr(), address.cast(), packet.bytes.len());
        let flushed = if self.coherent {
            Ok(())
        } else {
            // Flush the whole private allocation so the range also covers the
            // last non-coherent atom without touching unrelated data.
            let range = vk::MappedMemoryRange::default()
                .memory(block)
                .size(vk::WHOLE_SIZE);
            device
                .flush_mapped_memory_ranges(&[range])
                .map_err(|_| "decode buffer flush failed")
        };
        device.unmap_memory(block);
        flushed
    }
}

impl Drop for Input<'_> {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            if let Some(block) = self.allocation {
                self.device.free_memory(block, None);
            }
        }
    }
}

#[cfg(test)]
mod tests;
