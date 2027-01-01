// SPDX-License-Identifier: MIT
//! Host upload for one decode input range. No command submission.
use super::{packet::Packet, session::memory_type_with_flags, Result};
use ash::vk;

pub(super) struct Input<'a> {
    device: &'a ash::Device,
    pub(super) buffer: vk::Buffer,
    allocation: Option<vk::DeviceMemory>,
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
        let size = packet.bytes.len() as u64;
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

        let address = device
            .map_memory(block, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
            .map_err(|_| "decode buffer mapping failed")?;
        // Copy the entire aligned range, including deterministic zero padding.
        core::ptr::copy_nonoverlapping(packet.bytes.as_ptr(), address.cast(), packet.bytes.len());
        let flags = memory.memory_types[kind as usize].property_flags;
        let flushed = if flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT) {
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
        flushed?;
        Ok(input)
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
