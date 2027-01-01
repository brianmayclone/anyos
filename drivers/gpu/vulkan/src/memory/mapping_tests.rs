// SPDX-License-Identifier: MIT
//! Drive Block::buffer through the Vulkan entry points, including disposal of
//! the rejected allocation before the next type and binding only once.
extern crate std;
use super::*;
use ash::vk::Handle;
use core::{cell::RefCell, ffi::c_void, ptr};

#[derive(Debug, PartialEq)]
enum Call {
    Allocate(u32),
    Map(u32),
    Bind(u32),
    Free(u32),
    Destroy,
}
use Call::*;

struct Probe {
    mask: u32,
    failure: vk::Result,
    calls: Vec<Call>,
}

std::thread_local! {
    static PROBE: RefCell<Probe> = const { RefCell::new(Probe {
        mask: 0, failure: vk::Result::ERROR_MEMORY_MAP_FAILED, calls: Vec::new()
    }) };
}

// Each non-null allocation handle encodes its memory type plus one.
fn kind(memory: vk::DeviceMemory) -> u32 {
    (memory.as_raw() - 1) as u32
}

unsafe extern "system" fn create(_: vk::Device, _: *const vk::BufferCreateInfo,
    _: *const vk::AllocationCallbacks, out: *mut vk::Buffer) -> vk::Result {
    *out = vk::Buffer::from_raw(1);
    vk::Result::SUCCESS
}

unsafe extern "system" fn requirements(_: vk::Device, _: vk::Buffer, out: *mut vk::MemoryRequirements) {
    *out = vk::MemoryRequirements {
        size: crate::frame::CHUNK + crate::frame::UNIFORM_BYTES, alignment: 256,
        memory_type_bits: PROBE.with_borrow(|p| p.mask),
    };
}

unsafe extern "system" fn allocate_memory(_: vk::Device, info: *const vk::MemoryAllocateInfo,
    _: *const vk::AllocationCallbacks, out: *mut vk::DeviceMemory) -> vk::Result {
    let i = (*info).memory_type_index;
    PROBE.with_borrow_mut(|p| p.calls.push(Allocate(i)));
    *out = vk::DeviceMemory::from_raw(i as u64 + 1);
    vk::Result::SUCCESS
}

unsafe extern "system" fn map(_: vk::Device, memory: vk::DeviceMemory, _: u64, _: u64,
    _: vk::MemoryMapFlags, out: *mut *mut c_void) -> vk::Result {
    let i = kind(memory);
    PROBE.with_borrow_mut(|p| {
        p.calls.push(Map(i));
        if i == 4 {
            return p.failure;
        }
        // No writes through this mapping in the test.
        *out = ptr::dangling_mut();
        vk::Result::SUCCESS
    })
}

unsafe extern "system" fn bind(_: vk::Device, _: vk::Buffer, memory: vk::DeviceMemory, _: u64) -> vk::Result {
    PROBE.with_borrow_mut(|p| p.calls.push(Bind(kind(memory))));
    vk::Result::SUCCESS
}

unsafe extern "system" fn free(_: vk::Device, memory: vk::DeviceMemory, _: *const vk::AllocationCallbacks) {
    PROBE.with_borrow_mut(|p| p.calls.push(Free(kind(memory))));
}

unsafe extern "system" fn destroy(_: vk::Device, _: vk::Buffer, _: *const vk::AllocationCallbacks) {
    PROBE.with_borrow_mut(|p| p.calls.push(Destroy));
}

fn card() -> Card {
    let mut kinds = vk::PhysicalDeviceMemoryProperties::default();
    kinds.memory_heap_count = 2;
    kinds.memory_type_count = 5;
    for (ty, (heap, flags)) in kinds.memory_types.iter_mut().zip([(1, 0), (0, 1), (1, 6), (1, 14), (0, 7)]) {
        ty.heap_index = heap;
        ty.property_flags = vk::MemoryPropertyFlags::from_raw(flags);
    }
    // SAFETY: all Vulkan entry points used here have their matching ABI.
    // The test uses neither the instance nor any real driver.
    unsafe {
        Card {
            instance: ash::Instance::load_with(|_| ptr::null(), vk::Instance::null()),
            device: ash::Device::load_with(|name| match name.to_bytes() {
                b"vkCreateBuffer" => create as _,
                b"vkGetBufferMemoryRequirements" => requirements as _,
                b"vkAllocateMemory" => allocate_memory as _,
                b"vkMapMemory" => map as _,
                b"vkBindBufferMemory" => bind as _,
                b"vkFreeMemory" => free as _,
                b"vkDestroyBuffer" => destroy as _,
                _ => ptr::null(),
            }, vk::Device::null()),
            physical: vk::PhysicalDevice::null(), queue: vk::Queue::null(), family: 0,
            kinds, limits: Default::default(), anisotropy: false, processor: false,
            compressed: false, smooth_depth: false, place: None, shared_kind: Default::default(),
        }
    }
}

fn run(card: &Card, mask: u32, failure: vk::Result) -> (Result<u32>, Vec<Call>) {
    PROBE.with_borrow_mut(|p| *p = Probe { mask, failure, calls: Vec::new() });
    let usage = vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::VERTEX_BUFFER
        | vk::BufferUsageFlags::INDEX_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC;
    let size = crate::frame::CHUNK + crate::frame::UNIFORM_BYTES;
    let result = Block::buffer(card, size, usage, &SHARED).map(|block| {
        block.destroy(card);
        block.kind
    });
    (result, PROBE.with_borrow_mut(|p| core::mem::take(&mut p.calls)))
}

#[test]
fn retry_failed_map_before_binding_the_upload_buffer() {
    let (result, calls) = run(&card(), 0b11111, vk::Result::ERROR_MEMORY_MAP_FAILED);
    assert_eq!(result, Ok(2));
    assert_eq!(calls, [Allocate(4), Map(4), Free(4), Allocate(2), Map(2), Bind(2), Destroy, Free(2)]);
}

#[test]
fn never_retry_lost_device_or_use_masked_types() {
    let lost = vk::Result::ERROR_DEVICE_LOST;
    assert_eq!(run(&card(), 0b11111, lost), (Err(lost), vec![Allocate(4), Map(4), Free(4), Destroy]));
    assert_eq!(run(&card(), 0b01011, lost), (Ok(3), vec![Allocate(3), Map(3), Bind(3), Destroy, Free(3)]));
}

#[test]
fn reuse_a_working_shared_type_only_when_compatible() {
    let card = card();
    let fail = vk::Result::ERROR_MEMORY_MAP_FAILED;
    assert_eq!(run(&card, 0b11111, fail).0, Ok(2));
    assert_eq!(run(&card, 0b11111, fail), (Ok(2), vec![Allocate(2), Map(2), Bind(2), Destroy, Free(2)]));
    assert_eq!(run(&card, 0b01011, fail), (Ok(3), vec![Allocate(3), Map(3), Bind(3), Destroy, Free(3)]));
}
