// SPDX-License-Identifier: MIT
//! Noncoherent host mapping for one decode input buffer. Poison the bytes
//! before each upload so the test observes explicit zero padding.
use super::{event, std, Alloc, Case};
use ash::vk::{self, Handle};
use core::{
    cell::{Cell, UnsafeCell},
    ffi::c_void,
};

const BUFFER: u64 = 9;
const MEMORY: u64 = 19;
const SIZE: usize = 512;

std::thread_local! {
    static PROFILE: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    // All dispatch callbacks execute synchronously on the inspecting thread.
    static BYTES: UnsafeCell<[u8; SIZE]> = const { UnsafeCell::new([0; SIZE]) };
}

pub(super) fn profile(p: &vk::VideoProfileInfoKHR) {
    PROFILE.with(|v| v.set((p.video_codec_operation.as_raw(), p.luma_bit_depth.as_raw())));
}

fn invalid() -> vk::Result {
    event('!');
    vk::Result::ERROR_INITIALIZATION_FAILED
}

pub(super) unsafe extern "system" fn create(
    _: vk::Device,
    info: *const vk::BufferCreateInfo,
    _: Alloc,
    out: *mut vk::Buffer,
) -> vk::Result {
    let i = &*info;
    let list = i.p_next.cast::<vk::VideoProfileListInfoKHR>();
    if list.is_null()
        || (*list).s_type != vk::StructureType::VIDEO_PROFILE_LIST_INFO_KHR
        || (*list).profile_count != 1
        || (*list).p_profiles.is_null()
        || i.size != 128
        || i.usage != vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR
    {
        return invalid();
    }
    let p = &*(*list).p_profiles;
    if PROFILE.with(|v| v.get()) != (p.video_codec_operation.as_raw(), p.luma_bit_depth.as_raw()) {
        return invalid();
    }
    event('Y');
    *out = vk::Buffer::from_raw(BUFFER);
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn requirements(
    _: vk::Device,
    buffer: vk::Buffer,
    out: *mut vk::MemoryRequirements,
) {
    if buffer.as_raw() != BUFFER {
        event('!');
    }
    out.write(vk::MemoryRequirements {
        size: SIZE as u64,
        alignment: 256,
        memory_type_bits: 3,
    });
}

pub(super) unsafe fn allocate(
    info: &vk::MemoryAllocateInfo,
    out: *mut vk::DeviceMemory,
) -> vk::Result {
    let d = &*info.p_next.cast::<vk::MemoryDedicatedAllocateInfo>();
    if d.s_type != vk::StructureType::MEMORY_DEDICATED_ALLOCATE_INFO
        || !d.image.is_null()
        || d.buffer.as_raw() != BUFFER
        || info.memory_type_index != 0
        || info.allocation_size != SIZE as u64
    {
        return invalid();
    }
    event('J');
    *out = vk::DeviceMemory::from_raw(MEMORY);
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn bind(
    _: vk::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    offset: u64,
) -> vk::Result {
    if buffer.as_raw() != BUFFER || memory.as_raw() != MEMORY || offset != 0 {
        return invalid();
    }
    event('Z');
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn map(
    _: vk::Device,
    memory: vk::DeviceMemory,
    offset: u64,
    size: u64,
    flags: vk::MemoryMapFlags,
    out: *mut *mut c_void,
) -> vk::Result {
    if memory.as_raw() != MEMORY || offset != 0 || size != vk::WHOLE_SIZE || !flags.is_empty() {
        return invalid();
    }
    if event('K') == Case::Map {
        return vk::Result::ERROR_MEMORY_MAP_FAILED;
    }
    BYTES.with(|bytes| {
        bytes.get().write([0xa5; SIZE]);
        *out = bytes.get().cast();
    });
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn flush(
    _: vk::Device,
    count: u32,
    ranges: *const vk::MappedMemoryRange,
) -> vk::Result {
    if count != 1
        || ranges.is_null()
        || (*ranges).memory.as_raw() != MEMORY
        || (*ranges).offset != 0
        || (*ranges).size != vk::WHOLE_SIZE
    {
        return invalid();
    }
    let prefix: &[u8] = match PROFILE.with(|v| v.get().0) {
        codec if codec == vk::VideoCodecOperationFlagsKHR::DECODE_H264.as_raw() => {
            &[0, 0, 0, 1, 0x65, 0x80]
        }
        codec if codec == vk::VideoCodecOperationFlagsKHR::DECODE_H265.as_raw() => {
            &[0, 0, 0, 1, 0x26, 1, 0x80]
        }
        _ => return invalid(),
    };
    let mut expected = [0u8; 128];
    expected[..prefix.len()].copy_from_slice(prefix);
    if BYTES.with(|bytes| (&*bytes.get())[..128] != expected) {
        return invalid();
    }
    if event('f') == Case::Flush {
        return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    }
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn unmap(_: vk::Device, memory: vk::DeviceMemory) {
    event(if memory.as_raw() == MEMORY { 'k' } else { '!' });
}
pub(super) unsafe extern "system" fn destroy(_: vk::Device, buffer: vk::Buffer, _: Alloc) {
    event(if buffer.as_raw() == BUFFER { 'y' } else { '!' });
}
