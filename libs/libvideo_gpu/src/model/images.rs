// SPDX-License-Identifier: MIT
//! Model one layered DPB (7) and, when distinct, a separate output (8).
use super::std;
use super::{event, Alloc, Case, STATE};
use ash::vk::{self, Handle, ImageUsageFlags as Usage};
use core::{cell::Cell, ffi::c_void};

const EXTENT: vk::Extent3D = vk::Extent3D {
    width: 1920,
    height: 1088,
    depth: 1,
};
const BAD: vk::Result = vk::Result::ERROR_INITIALIZATION_FAILED;

std::thread_local! {
    static PROFILE: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

pub(super) fn profile(p: &vk::VideoProfileInfoKHR) {
    PROFILE.with(|v| v.set((p.video_codec_operation.as_raw(), p.luma_bit_depth.as_raw())));
}

fn format() -> vk::Format {
    if PROFILE.with(|v| v.get().1) == vk::VideoComponentBitDepthFlagsKHR::TYPE_10.as_raw() {
        vk::Format::G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16
    } else {
        vk::Format::G8_B8R8_2PLANE_420_UNORM
    }
}

fn invalid() -> vk::Result {
    event('!');
    BAD
}

unsafe fn image_id(next: *const c_void, fmt: vk::Format, usage: Usage) -> Option<u64> {
    let list = next.cast::<vk::VideoProfileListInfoKHR>();
    if list.is_null()
        || (*list).s_type != vk::StructureType::VIDEO_PROFILE_LIST_INFO_KHR
        || (*list).profile_count != 1
        || (*list).p_profiles.is_null()
    {
        return None;
    }
    let p = &*(*list).p_profiles;
    if fmt != format()
        || PROFILE.with(|v| v.get())
            != (p.video_codec_operation.as_raw(), p.luma_bit_depth.as_raw())
    {
        return None;
    }
    let dpb = Usage::VIDEO_DECODE_DPB_KHR;
    let dst = Usage::VIDEO_DECODE_DST_KHR | Usage::TRANSFER_SRC;
    let distinct = STATE.with(|s| matches!(s.borrow().0, Case::Distinct | Case::SecondView));
    match (distinct, usage) {
        (true, u) if u == dst => Some(8),
        (true, u) if u == dpb => Some(7),
        (false, u) if u == (dpb | dst) => Some(7),
        _ => None,
    }
}

pub(super) unsafe extern "system" fn limits(
    _: vk::PhysicalDevice,
    info: *const vk::PhysicalDeviceImageFormatInfo2,
    out: *mut vk::ImageFormatProperties2,
) -> vk::Result {
    let i = &*info;
    if image_id(i.p_next, i.format, i.usage).is_none()
        || i.ty != vk::ImageType::TYPE_2D
        || i.tiling != vk::ImageTiling::OPTIMAL
        || !i.flags.is_empty()
    {
        return invalid();
    }
    (*out).image_format_properties = vk::ImageFormatProperties {
        max_extent: EXTENT,
        max_mip_levels: 1,
        max_array_layers: if event('G') == Case::Layers {
            1
        } else {
            layers(7)
        },
        sample_counts: vk::SampleCountFlags::TYPE_1,
        max_resource_size: 1 << 28,
    };
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn create(
    _: vk::Device,
    info: *const vk::ImageCreateInfo,
    _: Alloc,
    out: *mut vk::Image,
) -> vk::Result {
    let i = &*info;
    let Some(id) = image_id(i.p_next, i.format, i.usage) else {
        return invalid();
    };
    if i.image_type != vk::ImageType::TYPE_2D
        || i.tiling != vk::ImageTiling::OPTIMAL
        || !i.flags.is_empty()
        || i.extent.width != super::expected_extent().width
        || i.extent.height != super::expected_extent().height
        || i.extent.depth != 1
        || i.mip_levels != 1
        || i.samples != vk::SampleCountFlags::TYPE_1
        || i.array_layers != layers(id)
    {
        return invalid();
    }
    event(if id == 7 { 'H' } else { 'O' });
    *out = vk::Image::from_raw(id);
    vk::Result::SUCCESS
}

pub(super) fn layers(id: u64) -> u32 {
    if id == 7 {
        STATE.with(|s| match s.borrow().0 {
            Case::AvcUpdate | Case::AvcUpdateFailure => 5,
            Case::HevcUpdate { .. } => 4,
            _ => 2,
        })
    } else {
        1
    }
}
fn size(id: u64) -> u64 {
    u64::from(layers(id)) << 23
}

pub(super) unsafe extern "system" fn requirements(
    _: vk::Device,
    image: vk::Image,
    out: *mut vk::MemoryRequirements,
) {
    out.write(vk::MemoryRequirements {
        size: size(image.as_raw()),
        alignment: 4096,
        memory_type_bits: 3,
    });
}

pub(super) unsafe fn allocate(
    info: &vk::MemoryAllocateInfo,
    out: *mut vk::DeviceMemory,
) -> vk::Result {
    let d = &*info.p_next.cast::<vk::MemoryDedicatedAllocateInfo>();
    let id = d.image.as_raw();
    if d.s_type != vk::StructureType::MEMORY_DEDICATED_ALLOCATE_INFO
        || !d.buffer.is_null()
        || !matches!(id, 7 | 8)
        || info.memory_type_index != 1
        || info.allocation_size != size(id)
    {
        return invalid();
    }
    event(if id == 7 { 'M' } else { 'N' });
    *out = vk::DeviceMemory::from_raw(id + 10);
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn bind(
    _: vk::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
    offset: u64,
) -> vk::Result {
    let id = image.as_raw();
    if !matches!(id, 7 | 8) || memory.as_raw() != id + 10 || offset != 0 {
        return invalid();
    }
    if event(if id == 7 { 'T' } else { 'U' }) == Case::ImageBind {
        return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    }
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn view(
    _: vk::Device,
    info: *const vk::ImageViewCreateInfo,
    _: Alloc,
    out: *mut vk::ImageView,
) -> vk::Result {
    let i = &*info;
    let id = i.image.as_raw();
    let ty = if id == 7 {
        vk::ImageViewType::TYPE_2D_ARRAY
    } else {
        vk::ImageViewType::TYPE_2D
    };
    let range = i.subresource_range;
    if !matches!(id, 7 | 8)
        || i.view_type != ty
        || i.format != format()
        || range.aspect_mask != vk::ImageAspectFlags::COLOR
        || range.base_mip_level != 0
        || range.level_count != 1
        || range.base_array_layer != 0
        || range.layer_count != layers(id)
    {
        return invalid();
    }
    if event(if id == 7 { 'V' } else { 'W' }) == Case::SecondView && id == 8 {
        return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    }
    *out = vk::ImageView::from_raw(id + 20);
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn drop_view(_: vk::Device, view: vk::ImageView, _: Alloc) {
    event(match view.as_raw() {
        27 => 'v',
        28 => 'w',
        _ => '!',
    });
}
pub(super) unsafe extern "system" fn drop_image(_: vk::Device, image: vk::Image, _: Alloc) {
    event(match image.as_raw() {
        7 => 'h',
        8 => 'o',
        _ => '!',
    });
}
