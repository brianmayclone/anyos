// SPDX-License-Identifier: MIT
//! Decoder reference and output pictures. The DPB slots share an array
//! even when the device cannot use separate images for reference pictures.
use super::{session::memory_type, Result};
use ash::vk;

pub(super) struct Plan<'a> {
    pub profile: &'a vk::VideoProfileInfoKHR<'a>,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
    pub slots: u32,
    pub references: vk::ImageUsageFlags,
    pub output: Option<vk::ImageUsageFlags>,
}

impl Plan<'_> {
    pub unsafe fn supports(
        &self,
        instance: &ash::Instance,
        card: vk::PhysicalDevice,
        usage: vk::ImageUsageFlags,
        layers: u32,
    ) -> bool {
        let mut list =
            vk::VideoProfileListInfoKHR::default().profiles(core::slice::from_ref(self.profile));
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(self.format)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .push_next(&mut list);
        let mut props = vk::ImageFormatProperties2::default();
        if instance
            .get_physical_device_image_format_properties2(card, &info, &mut props)
            .is_err()
        {
            return false;
        }
        let limits = props.image_format_properties;
        limits.max_array_layers >= layers
            && limits.max_mip_levels >= 1
            && limits.max_extent.width >= self.extent.width
            && limits.max_extent.height >= self.extent.height
            && limits.max_extent.depth >= 1
            && limits.sample_counts.contains(vk::SampleCountFlags::TYPE_1)
    }

    pub unsafe fn allocate<'d>(
        &self,
        device: &'d ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
    ) -> Result<Pictures<'d>> {
        let _references = self.create(device, memory, self.references, self.slots)?;
        let _output = self
            .output
            .map(|usage| self.create(device, memory, usage, 1))
            .transpose()?;
        Ok(Pictures {
            _output,
            _references,
        })
    }

    unsafe fn create<'d>(
        &self,
        device: &'d ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        usage: vk::ImageUsageFlags,
        layers: u32,
    ) -> Result<Picture<'d>> {
        let mut list =
            vk::VideoProfileListInfoKHR::default().profiles(core::slice::from_ref(self.profile));
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(self.format)
            .extent(vk::Extent3D {
                width: self.extent.width,
                height: self.extent.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(layers)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut list);
        let image = device
            .create_image(&info, None)
            .map_err(|_| "video image creation failed")?;
        let mut picture = Picture {
            device,
            image,
            allocation: None,
            view: None,
        };
        let r = device.get_image_memory_requirements(image);
        if r.size == 0 || !r.alignment.is_power_of_two() {
            return Err("invalid video image requirements");
        }
        let kind = memory_type(memory, r.memory_type_bits, r.size)
            .ok_or("no compatible video image memory")?;
        // Use one dedicated allocation per image, also for devices requiring it.
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(r.size)
            .memory_type_index(kind)
            .push_next(&mut dedicated);
        let block = device
            .allocate_memory(&alloc, None)
            .map_err(|_| "video image allocation failed")?;
        picture.allocation = Some(block);
        device
            .bind_image_memory(image, block, 0)
            .map_err(|_| "video image binding failed")?;

        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(layers);
        let view = vk::ImageViewCreateInfo::default()
            .image(image)
            .format(self.format)
            .view_type(if layers == 1 {
                vk::ImageViewType::TYPE_2D
            } else {
                vk::ImageViewType::TYPE_2D_ARRAY
            })
            .subresource_range(range);
        picture.view = Some(
            device
                .create_image_view(&view, None)
                .map_err(|_| "video image view creation failed")?,
        );
        Ok(picture)
    }
}

pub(super) struct Pictures<'a> {
    _output: Option<Picture<'a>>,
    _references: Picture<'a>,
}

struct Picture<'a> {
    device: &'a ash::Device,
    image: vk::Image,
    allocation: Option<vk::DeviceMemory>,
    view: Option<vk::ImageView>,
}

impl Drop for Picture<'_> {
    fn drop(&mut self) {
        // Submitted pictures are retained until completion.
        unsafe {
            if let Some(view) = self.view {
                self.device.destroy_image_view(view, None);
            }
            self.device.destroy_image(self.image, None);
            if let Some(block) = self.allocation {
                self.device.free_memory(block, None);
            }
        }
    }
}

impl Pictures<'_> {
    pub(super) fn handles(&self) -> Result<[(vk::Image, vk::ImageView); 2]> {
        let dpb = &self._references;
        let output = self._output.as_ref().unwrap_or(dpb);
        Ok([
            (dpb.image, dpb.view.ok_or("missing DPB view")?),
            (output.image, output.view.ok_or("missing output view")?),
        ])
    }
}
