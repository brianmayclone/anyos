// SPDX-License-Identifier: MIT
//! Private storage required by a video session, separate from reference
//! images, compressed data and the destination image.
use super::Result;
use alloc::{vec, vec::Vec};
use ash::{khr, vk};
use core::ptr;

/// Own the session before querying its requirements so every error, including
/// a partial allocation, runs the same cleanup. No commands are submitted.
pub(super) struct Session<'a> {
    device: &'a ash::Device,
    api: khr::video_queue::Device,
    pub(super) handle: vk::VideoSessionKHR,
    pub(super) parameters: Option<vk::VideoSessionParametersKHR>,
    allocations: Vec<vk::DeviceMemory>,
}

impl<'a> Session<'a> {
    pub(super) unsafe fn open(
        instance: &ash::Instance,
        card: vk::PhysicalDevice,
        device: &'a ash::Device,
        info: &vk::VideoSessionCreateInfoKHR<'_>,
        codec: vk::VideoCodecOperationFlagsKHR,
    ) -> Result<Self> {
        let api = khr::video_queue::Device::new(instance, device);
        let mut handle = vk::VideoSessionKHR::null();
        (api.fp().create_video_session_khr)(device.handle(), info, ptr::null(), &mut handle)
            .result()
            .map_err(|_| "vkCreateVideoSessionKHR failed")?;
        let mut session = Self {
            device,
            api,
            handle,
            parameters: None,
            allocations: Vec::new(),
        };
        session.bind(&instance.get_physical_device_memory_properties(card))?;
        session.create_parameters(codec)?;
        Ok(session)
    }

    // Reserve room for one IDR's parameter sets. Start without a template or records.
    unsafe fn create_parameters(&mut self, codec: vk::VideoCodecOperationFlagsKHR) -> Result<()> {
        let mut avc = vk::VideoDecodeH264SessionParametersCreateInfoKHR::default()
            .max_std_sps_count(1)
            .max_std_pps_count(1);
        let mut hevc = vk::VideoDecodeH265SessionParametersCreateInfoKHR::default()
            .max_std_vps_count(1)
            .max_std_sps_count(1)
            .max_std_pps_count(1);
        let info = vk::VideoSessionParametersCreateInfoKHR::default().video_session(self.handle);
        let info = match codec {
            vk::VideoCodecOperationFlagsKHR::DECODE_H264 => info.push_next(&mut avc),
            vk::VideoCodecOperationFlagsKHR::DECODE_H265 => info.push_next(&mut hevc),
            _ => return Err("unsupported parameter codec"),
        };
        let mut handle = vk::VideoSessionParametersKHR::null();
        (self.api.fp().create_video_session_parameters_khr)(
            self.device.handle(),
            &info,
            ptr::null(),
            &mut handle,
        )
        .result()
        .map_err(|_| "vkCreateVideoSessionParametersKHR failed")?;
        if handle == vk::VideoSessionParametersKHR::null() {
            return Err("missing video session parameters handle");
        }
        self.parameters = Some(handle);
        Ok(())
    }

    /// Call once on a freshly created session with exclusive host access.
    pub(super) unsafe fn update(&self, parameters: super::Parameters<'_>) -> Result<()> {
        use core::slice::from_ref;
        let handle = self
            .parameters
            .ok_or("missing video session parameters handle")?;
        let send = |update: &vk::VideoSessionParametersUpdateInfoKHR<'_>| {
            (self.api.fp().update_video_session_parameters_khr)(
                self.device.handle(),
                handle,
                update,
            )
            .result()
            .map_err(|_| "vkUpdateVideoSessionParametersKHR failed")
        };
        match parameters {
            super::Parameters::Avc(pair) => pair.with_records(|sps, pps| {
                let mut add = vk::VideoDecodeH264SessionParametersAddInfoKHR::default()
                    .std_sp_ss(from_ref(sps))
                    .std_pp_ss(from_ref(pps));
                send(
                    &vk::VideoSessionParametersUpdateInfoKHR::default()
                        .update_sequence_count(1)
                        .push_next(&mut add),
                )
            }),
            super::Parameters::Hevc(triple) => triple.with_records(|vps, sps, pps| {
                let mut add = vk::VideoDecodeH265SessionParametersAddInfoKHR::default()
                    .std_vp_ss(from_ref(vps))
                    .std_sp_ss(from_ref(sps))
                    .std_pp_ss(from_ref(pps));
                send(
                    &vk::VideoSessionParametersUpdateInfoKHR::default()
                        .update_sequence_count(1)
                        .push_next(&mut add),
                )
            }),
        }
    }

    unsafe fn bind(&mut self, memory: &vk::PhysicalDeviceMemoryProperties) -> Result<()> {
        let query = self.api.fp().get_video_session_memory_requirements_khr;
        let device = self.device.handle();
        let mut count = 0;
        query(device, self.handle, &mut count, ptr::null_mut())
            .result()
            .map_err(|_| "video memory count failed")?;
        if count == 0 {
            return Ok(());
        }
        // Keep the diagnostic bounded even if a provider returns a bad count.
        if count > 256 {
            return Err("too many video memory requirements");
        }
        let mut requirements =
            vec![vk::VideoSessionMemoryRequirementsKHR::default(); count as usize];
        query(device, self.handle, &mut count, requirements.as_mut_ptr())
            .result()
            .map_err(|_| "video memory requirements failed")?;
        if count as usize != requirements.len() {
            return Err("video memory requirements changed");
        }
        let mut remaining = *memory;
        let mut plan = Vec::with_capacity(requirements.len());
        for (i, request) in requirements.iter().enumerate() {
            let index = request.memory_bind_index;
            if requirements[..i]
                .iter()
                .any(|r| r.memory_bind_index == index)
            {
                return Err("repeated video memory binding");
            }
            let r = request.memory_requirements;
            if r.size == 0 || !r.alignment.is_power_of_two() {
                return Err("invalid video memory layout");
            }
            let kind = memory_type(&remaining, r.memory_type_bits, r.size)
                .ok_or("no compatible video memory")?;
            let heap = remaining.memory_types[kind as usize].heap_index as usize;
            remaining.memory_heaps[heap].size -= r.size;
            plan.push((index, r.size, kind));
        }

        // Separate allocations at offset zero satisfy every required alignment.
        self.allocations.reserve(plan.len());
        let mut binds = Vec::with_capacity(plan.len());
        for (index, size, kind) in plan {
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(size)
                .memory_type_index(kind);
            let block = self
                .device
                .allocate_memory(&info, None)
                .map_err(|_| "video memory allocation failed")?;
            self.allocations.push(block);
            binds.push(
                vk::BindVideoSessionMemoryInfoKHR::default()
                    .memory_bind_index(index)
                    .memory(block)
                    .memory_size(size),
            );
        }
        (self.api.fp().bind_video_session_memory_khr)(device, self.handle, count, binds.as_ptr())
            .result()
            .map_err(|_| "vkBindVideoSessionMemoryKHR failed")
    }
}

pub(super) fn memory_type(
    memory: &vk::PhysicalDeviceMemoryProperties,
    bits: u32,
    size: u64,
) -> Option<u32> {
    memory_type_with_flags(memory, bits, size, vk::MemoryPropertyFlags::empty())
}

pub(super) fn memory_type_with_flags(
    memory: &vk::PhysicalDeviceMemoryProperties,
    bits: u32,
    size: u64,
    required: vk::MemoryPropertyFlags,
) -> Option<u32> {
    use vk::MemoryPropertyFlags as Flags;
    // This probe enables no protected, lazy-image or AMD coherent memory features.
    let excluded = Flags::PROTECTED | Flags::LAZILY_ALLOCATED | Flags::DEVICE_COHERENT_AMD;
    memory
        .memory_types
        .iter()
        .take(memory.memory_type_count as usize)
        .enumerate()
        .filter(|(i, m)| bits & (1u32 << i) != 0 && !m.property_flags.intersects(excluded))
        .filter(|(_, m)| m.property_flags.contains(required))
        .filter(|(_, m)| {
            m.heap_index < memory.memory_heap_count
                && memory
                    .memory_heaps
                    .get(m.heap_index as usize)
                    .is_some_and(|heap| size <= heap.size)
        })
        .min_by_key(|(_, m)| !m.property_flags.contains(Flags::DEVICE_LOCAL))
        .map(|(i, _)| i as u32)
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        unsafe {
            if let Some(parameters) = self.parameters.take() {
                (self.api.fp().destroy_video_session_parameters_khr)(
                    self.device.handle(),
                    parameters,
                    ptr::null(),
                );
            }
            (self.api.fp().destroy_video_session_khr)(
                self.device.handle(),
                self.handle,
                ptr::null(),
            );
            for block in self.allocations.drain(..).rev() {
                self.device.free_memory(block, None);
            }
        }
    }
}

#[test]
fn memory_limits_and_special_types() {
    use vk::MemoryPropertyFlags as Flags;
    let mut m = vk::PhysicalDeviceMemoryProperties::default();
    m.memory_type_count = 5;
    m.memory_heap_count = 2;
    m.memory_heaps[0].size = 8192;
    m.memory_heaps[1].size = 4096;
    m.memory_types[0].property_flags = Flags::HOST_VISIBLE;
    m.memory_types[1].property_flags = Flags::DEVICE_LOCAL;
    m.memory_types[1].heap_index = 1;
    m.memory_types[2].property_flags = Flags::PROTECTED;
    m.memory_types[3].property_flags = Flags::LAZILY_ALLOCATED;
    m.memory_types[4].property_flags = Flags::DEVICE_COHERENT_AMD;
    assert_eq!(memory_type(&m, 3, 4096), Some(1));
    assert_eq!(memory_type(&m, 3, 8192), Some(0));
    assert_eq!(memory_type(&m, 2, 8192), None);
    assert_eq!(memory_type(&m, !3, 1024), None);
    m.memory_types[1].heap_index = 2;
    assert_eq!(memory_type(&m, 2, 1), None);
}
