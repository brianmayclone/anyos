// SPDX-License-Identifier: MIT
//! Non-coherent staging for the guest fixture only. Each Vulkan handle owns
//! a private allocation or borrows the current synchronous command's input.
use super::{vk, Cmd, Device, Handle, HevcReferences, HevcResources, Instance, Status};
use anyos_std::{Box, Vec};
use core::{
    cell::Cell,
    ffi::{c_void, CStr},
    ptr,
};
use libvideo_gpu::HevcComparison;

const DEVICE: u64 = 3;
const LIMIT: u64 = 1 << 20;
const ERROR: Status = Status::ERROR_INITIALIZATION_FAILED;
type Callbacks<'a> = *const vk::AllocationCallbacks<'a>;

struct Buffer {
    size: u64,
    memory: vk::DeviceMemory,
}

struct Memory {
    host: Vec<u8>,
    transfer: Vec<u8>,
    mapped: *mut u8,
    flushed: bool,
    dirty: bool,
    next: u64,
}

struct Frame<'a> {
    planes: &'a [u8],
    image: vk::Image,
    layer: u32,
    tag: u64,
    copied: Cell<bool>,
    omit: bool,
}

// Only the comparison device dispatches here. Buffer and memory tokens are
// Box::into_raw addresses. Staging owns them until destroy/free respectively.
unsafe extern "system" fn create(
    device: vk::Device,
    info: *const vk::BufferCreateInfo,
    _: Callbacks,
    out: *mut vk::Buffer,
) -> Status {
    let info = &*info;
    if device.as_raw() != DEVICE
        || !(1..=LIMIT).contains(&info.size)
        || info.usage != vk::BufferUsageFlags::TRANSFER_DST
    {
        return ERROR;
    }
    let b = Box::new(Buffer {
        size: info.size,
        memory: vk::DeviceMemory::null(),
    });
    out.write(vk::Buffer::from_raw(Box::into_raw(b) as u64));
    Status::SUCCESS
}

unsafe extern "system" fn requirements(
    _: vk::Device,
    buffer: vk::Buffer,
    out: *mut vk::MemoryRequirements,
) {
    let size = (*(buffer.as_raw() as *const Buffer)).size;
    out.write(vk::MemoryRequirements {
        size,
        alignment: 16,
        memory_type_bits: 1,
    });
}

unsafe extern "system" fn allocate(
    _: vk::Device,
    info: *const vk::MemoryAllocateInfo,
    _: Callbacks,
    out: *mut vk::DeviceMemory,
) -> Status {
    let info = &*info;
    if info.memory_type_index != 0 || !(1..=LIMIT).contains(&info.allocation_size) {
        return ERROR;
    }
    let mut m = Box::new(Memory {
        host: Vec::new(),
        transfer: Vec::new(),
        mapped: ptr::null_mut(),
        flushed: false,
        dirty: false,
        next: 0,
    });
    let size = info.allocation_size as usize;
    for bytes in [&mut m.host, &mut m.transfer] {
        if bytes.try_reserve_exact(size).is_err() {
            return Status::ERROR_OUT_OF_HOST_MEMORY;
        }
        bytes.resize(size, 0);
    }
    out.write(vk::DeviceMemory::from_raw(Box::into_raw(m) as u64));
    Status::SUCCESS
}

unsafe extern "system" fn bind(
    _: vk::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    offset: u64,
) -> Status {
    let b = &mut *(buffer.as_raw() as *mut Buffer);
    let m = &*(memory.as_raw() as *const Memory);
    if offset != 0 || b.memory != vk::DeviceMemory::null() || b.size != m.host.len() as u64 {
        return ERROR;
    }
    b.memory = memory;
    Status::SUCCESS
}

unsafe extern "system" fn map(
    _: vk::Device,
    memory: vk::DeviceMemory,
    offset: u64,
    size: u64,
    _: vk::MemoryMapFlags,
    out: *mut *mut c_void,
) -> Status {
    let m = &mut *(memory.as_raw() as *mut Memory);
    if !m.mapped.is_null() || offset != 0 || size != vk::WHOLE_SIZE {
        return Status::ERROR_MEMORY_MAP_FAILED;
    }
    m.mapped = m.host.as_mut_ptr();
    out.write(m.mapped.cast());
    Status::SUCCESS
}

unsafe extern "system" fn synchronize<const FLUSH: bool>(
    _: vk::Device,
    count: u32,
    ranges: *const vk::MappedMemoryRange,
) -> Status {
    if count != 1 || (*ranges).offset != 0 || (*ranges).size != vk::WHOLE_SIZE {
        return ERROR;
    }
    let m = &mut *((*ranges).memory.as_raw() as *mut Memory);
    if m.mapped.is_null() || m.dirty == FLUSH {
        return ERROR;
    }
    // The host pointer is used only while mapped, before Staging borrows
    // the bytes for comparison. Transfer storage is a separate allocation.
    let len = m.transfer.len();
    if FLUSH {
        ptr::copy_nonoverlapping(m.mapped, m.transfer.as_mut_ptr(), len);
        m.flushed = true;
    } else {
        ptr::copy_nonoverlapping(m.transfer.as_ptr(), m.mapped, len);
        m.dirty = false;
    }
    Status::SUCCESS
}

unsafe extern "system" fn unmap(_: vk::Device, memory: vk::DeviceMemory) {
    (*(memory.as_raw() as *mut Memory)).mapped = ptr::null_mut();
}

unsafe extern "system" fn destroy(_: vk::Device, buffer: vk::Buffer, _: Callbacks) {
    drop(Box::from_raw(buffer.as_raw() as *mut Buffer));
}

unsafe extern "system" fn free(_: vk::Device, memory: vk::DeviceMemory, _: Callbacks) {
    drop(Box::from_raw(memory.as_raw() as *mut Memory));
}

unsafe extern "system" fn copy(
    cmd: Cmd,
    image: vk::Image,
    layout: vk::ImageLayout,
    buffer: vk::Buffer,
    count: u32,
    regions: *const vk::BufferImageCopy,
) {
    // The caller keeps Frame alive until execute returns. Never interpret
    // image handles as addresses. The source is always the supplied fixture.
    let frame = &*(cmd.as_raw() as *const Frame<'_>);
    if count != 2 || image != frame.image || layout != vk::ImageLayout::TRANSFER_SRC_OPTIMAL {
        return;
    }
    let b = &*(buffer.as_raw() as *const Buffer);
    if b.memory == vk::DeviceMemory::null() || b.size != frame.planes.len() as u64 {
        return;
    }
    let m = &mut *(b.memory.as_raw() as *mut Memory);
    if !m.flushed || !m.mapped.is_null() || m.dirty || frame.tag != m.next {
        return;
    }
    let regions = core::slice::from_raw_parts(regions, 2);
    let y = regions[0].image_extent;
    let uv = regions[1].image_extent;
    let luma_samples = u64::from(y.width) * u64::from(y.height);
    if y.width % 2 != 0
        || y.height % 2 != 0
        || uv.width != y.width / 2
        || uv.height != y.height / 2
        || (luma_samples != b.size * 2 / 3 && luma_samples != b.size / 3)
    {
        return;
    }
    for (i, region) in regions.iter().enumerate() {
        let (aspect, offset) = if i == 0 {
            (vk::ImageAspectFlags::PLANE_0, 0)
        } else {
            (vk::ImageAspectFlags::PLANE_1, b.size * 2 / 3)
        };
        if region.buffer_offset != offset
            || region.image_subresource.aspect_mask != aspect
            || region.image_extent.depth != 1
            || region.image_subresource.layer_count != 1
            || region.image_subresource.base_array_layer != frame.layer
            || region.image_subresource.mip_level != 0
            || region.image_offset != vk::Offset3D::default()
            || region.buffer_row_length != 0
            || region.buffer_image_height != 0
        {
            return;
        }
    }
    // A completed transfer with no writes must still fail the pixel comparison.
    if !frame.omit {
        m.transfer.copy_from_slice(frame.planes);
    }
    m.flushed = false;
    m.dirty = true;
    m.next += 1;
    frame.copied.set(true);
}

fn load(name: &CStr) -> *const c_void {
    match name.to_bytes() {
        b"vkCreateBuffer" => create as vk::PFN_vkCreateBuffer as *const c_void,
        b"vkGetBufferMemoryRequirements" => {
            requirements as vk::PFN_vkGetBufferMemoryRequirements as *const c_void
        }
        b"vkAllocateMemory" => allocate as vk::PFN_vkAllocateMemory as *const c_void,
        b"vkBindBufferMemory" => bind as vk::PFN_vkBindBufferMemory as *const c_void,
        b"vkMapMemory" => map as vk::PFN_vkMapMemory as *const c_void,
        b"vkFlushMappedMemoryRanges" => {
            synchronize::<true> as vk::PFN_vkFlushMappedMemoryRanges as *const c_void
        }
        b"vkInvalidateMappedMemoryRanges" => {
            synchronize::<false> as vk::PFN_vkInvalidateMappedMemoryRanges as *const c_void
        }
        b"vkUnmapMemory" => unmap as vk::PFN_vkUnmapMemory as *const c_void,
        b"vkDestroyBuffer" => destroy as vk::PFN_vkDestroyBuffer as *const c_void,
        b"vkFreeMemory" => free as vk::PFN_vkFreeMemory as *const c_void,
        b"vkCmdCopyImageToBuffer" => copy as vk::PFN_vkCmdCopyImageToBuffer as *const c_void,
        _ => super::load(name),
    }
}

pub fn comparison_device() -> (Device, vk::PhysicalDeviceMemoryProperties) {
    let mut memory = vk::PhysicalDeviceMemoryProperties::default();
    memory.memory_heap_count = 1;
    memory.memory_heaps[0].size = LIMIT;
    memory.memory_type_count = 1;
    memory.memory_types[0].property_flags = vk::MemoryPropertyFlags::HOST_VISIBLE;
    // SAFETY: local dispatch only, including all extension functions.
    let device = unsafe { Device::load_with(load, vk::Device::from_raw(DEVICE)) };
    (device, memory)
}

/// # Safety
/// The comparison must have been created with comparison_device().
pub unsafe fn compare_frame(
    comparison: &mut HevcComparison<'_, '_>,
    r: &HevcResources,
    plan: &HevcReferences,
    planes: &[u8],
    tag: u64,
) -> Result<(), &'static str> {
    let frame = Frame {
        planes,
        image: r.output,
        layer: if r.output == r.dpb {
            plan.with_slots(
                r.dpb_view,
                vk::Extent2D {
                    width: 128,
                    height: 96,
                },
                r.layers,
                |setup, _| setup.slot_index as u32,
            )?
        } else {
            0
        },
        tag,
        copied: Cell::new(false),
        omit: false,
    };
    // SAFETY: the guest creates this comparison on comparison_device().
    // No dispatch retains the command or its borrowed frame after the call.
    unsafe {
        let instance = Instance::load_with(super::load, vk::Instance::from_raw(DEVICE));
        let queue = vk::Queue::from_raw(DEVICE);
        let cmd = Cmd::from_raw(ptr::addr_of!(frame) as u64);
        comparison.execute(&instance, queue, cmd, r, plan)?;
    }
    if !frame.copied.get() {
        return Err("missing HEVC staging fixture copy");
    }
    Ok(())
}

/// # Safety
/// Use only with comparison_device() and the synchronous local dispatch.
pub unsafe fn compare_avc(
    comparison: &mut libvideo_gpu::AvcComparison<'_, '_>,
    r: &super::VideoResources,
    plan: &super::AvcFrame,
    planes: &[u8],
    tag: u16,
    omit: bool,
) -> Result<(), &'static str> {
    let frame = Frame {
        planes,
        image: r.output,
        layer: if r.output == r.dpb {
            u32::from(tag % 2)
        } else {
            0
        },
        tag: u64::from(tag),
        copied: Cell::new(false),
        omit,
    };
    let instance = Instance::load_with(super::load, vk::Instance::from_raw(DEVICE));
    let cmd = Cmd::from_raw(ptr::addr_of!(frame) as u64);
    let result = comparison.execute(&instance, vk::Queue::from_raw(DEVICE), cmd, r, plan);
    if !frame.copied.get() {
        return Err("missing AVC staging fixture transfer");
    }
    result
}
