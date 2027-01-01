// SPDX-License-Identifier: MIT
//! The Vulkan device of the process, the same for a graphics card and for the
//! processor.

use alloc::vec::Vec;
use crate::place;
use ash::vk;
use libgpu::adapters;

pub type Result<T> = core::result::Result<T, vk::Result>;

const LIBRARY: &str = "/Libraries/libvulkan.so";

pub struct Card {
    pub instance: ash::Instance,
    pub physical: vk::PhysicalDevice,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub family: u32,
    pub kinds: vk::PhysicalDeviceMemoryProperties,
    pub limits: vk::PhysicalDeviceLimits,
    /// Smooth levels of surfaces seen at a flat angle.
    pub anisotropy: bool,
    /// The processor does the work of the card.
    pub processor: bool,
    pub compressed: bool,
    /// Depth textures can be blended between their points.
    pub smooth_depth: bool,
    /// Place of the card on the PCI bus, see `place.rs`.
    pub place: Option<u16>,
}

impl Card {
    /// `only_card`: not if the processor does the work.
    pub fn open(only_card: bool) -> Result<Self> {
        let library = libgpu::Library::open(LIBRARY).ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
        // SAFETY: the library exports this name with this type and stays loaded.
        unsafe {
            let get = library.symbol::<vk::PFN_vkGetInstanceProcAddr>("vkGetInstanceProcAddr")
                .ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
            Self::choose(&ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr: get }), only_card)
        }
    }

    unsafe fn choose(entry: &ash::Entry, only_card: bool) -> Result<Self> {
        let about = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let instance = entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&about), None)?;
        let found = Self::with_instance(&instance, only_card);
        if found.is_err() {
            instance.destroy_instance(None);
        }
        found
    }

    unsafe fn with_instance(instance: &ash::Instance, only_card: bool) -> Result<Self> {
        let rank = |card: &vk::PhysicalDevice| match instance.get_physical_device_properties(*card).device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 0,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
            vk::PhysicalDeviceType::CPU => 3,
            _ => 2,
        };
        let physical = instance.enumerate_physical_devices()?.into_iter().min_by_key(rank)
            .ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
        if only_card && rank(&physical) == 3 {
            return Err(vk::Result::ERROR_INCOMPATIBLE_DRIVER);
        }
        let family = instance.get_physical_device_queue_family_properties(physical).iter()
            .position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)? as u32;
        let has = instance.get_physical_device_features(physical);
        let features = vk::PhysicalDeviceFeatures {
            sampler_anisotropy: has.sampler_anisotropy,
            texture_compression_bc: has.texture_compression_bc,
            large_points: has.large_points,
            ..Default::default()
        };
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.0])];
        let device = instance.create_device(
            physical, &vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_features(&features), None)?;
        let about = instance.get_physical_device_properties(physical);
        if let Ok(name) = about.device_name_as_c_str() {
            libsyscall::serial_println!("[vulkan] {}", name.to_str().unwrap_or("?"));
        }
        // The program is bound to a card by now.
        let place = match about.device_type {
            vk::PhysicalDeviceType::CPU => None,
            _ => place::find(place::ask(instance, physical), adapters::in_virtual_card(), (0..).map_while(adapters::get)),
        };
        let depth = instance.get_physical_device_format_properties(physical, vk::Format::D32_SFLOAT);
        Ok(Self {
            queue: device.get_device_queue(family, 0),
            kinds: instance.get_physical_device_memory_properties(physical),
            limits: about.limits,
            // Up to eight samples for one cost a processor most of its time.
            anisotropy: has.sampler_anisotropy != 0 && about.device_type != vk::PhysicalDeviceType::CPU,
            processor: about.device_type == vk::PhysicalDeviceType::CPU,
            compressed: has.texture_compression_bc != 0,
            smooth_depth: depth.optimal_tiling_features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR),
            place, instance: instance.clone(), physical, device, family,
        })
    }

    /// The kind of memory with the first of the wishes that one fulfils.
    pub fn memory_kind(&self, bits: u32, wishes: &[vk::MemoryPropertyFlags]) -> Result<u32> {
        wishes.iter()
            .find_map(|wish| (0..self.kinds.memory_type_count).find(|&i| {
                bits >> i & 1 != 0 && self.kinds.memory_types[i as usize].property_flags.contains(*wish)
            }))
            .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
    }

    pub fn close(self) {
        // SAFETY: the caller has destroyed everything that belongs to the device.
        unsafe {
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

/// Vulkan takes several objects at once, we mostly need one.
pub fn only<T: Copy>(made: Vec<T>) -> Result<T> {
    made.first().copied().ok_or(vk::Result::ERROR_UNKNOWN)
}
