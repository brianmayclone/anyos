// SPDX-License-Identifier: MIT
//! Test reuse of a bound 16-byte buffer backed by a larger allocation.
extern crate std;

use super::*;
use ash::vk::Handle;
use core::{
    cell::{Cell, UnsafeCell},
    ffi::c_void,
    ptr,
};

std::thread_local! {
    static DATA: UnsafeCell<[u8;32]> = const { UnsafeCell::new([0xab;32]) };
    static NULL: Cell<bool> = const { Cell::new(false) };
    static EVENTS: Cell<u32> = const { Cell::new(0) };
}

fn event(n: u32) {
    EVENTS.with(|v| v.set(v.get().wrapping_mul(10).wrapping_add(n)));
}

unsafe extern "system" fn map(
    _: vk::Device,
    _: vk::DeviceMemory,
    _: u64,
    _: u64,
    _: vk::MemoryMapFlags,
    out: *mut *mut c_void,
) -> vk::Result {
    event(1);
    *out = if NULL.with(Cell::get) {
        ptr::null_mut()
    } else {
        DATA.with(|v| v.get().cast())
    };
    vk::Result::SUCCESS
}
unsafe extern "system" fn flush(
    _: vk::Device,
    _: u32,
    _: *const vk::MappedMemoryRange,
) -> vk::Result {
    event(2);
    vk::Result::SUCCESS
}
unsafe extern "system" fn unmap(_: vk::Device, _: vk::DeviceMemory) {
    event(3);
}

#[test]
fn repeated_writes_respect_buffer_capacity_and_unmap_null_results() {
    let device = unsafe {
        ash::Device::load_with(
            |name| match name.to_bytes() {
                b"vkMapMemory" => map as *const c_void,
                b"vkFlushMappedMemoryRanges" => flush as *const c_void,
                b"vkUnmapMemory" => unmap as *const c_void,
                _ => ptr::null(),
            },
            vk::Device::from_raw(1),
        )
    };
    // No Vulkan resources were allocated by this mock.
    let mut input = core::mem::ManuallyDrop::new(Input {
        device: &device,
        buffer: vk::Buffer::from_raw(2),
        allocation: Some(vk::DeviceMemory::from_raw(3)),
        capacity: 16,
        coherent: false,
    });
    let packet =
        |size| Packet::from_mp4(crate::Profile::HevcMain, &[3, 0x26, 1, 0x80], 1, size).unwrap();
    let mut empty = packet(8);
    empty.bytes.clear();
    unsafe {
        assert!(input.write(&empty).is_err());
        assert!(input.write(&packet(32)).is_err());
        assert_eq!(EVENTS.with(Cell::take), 0);
        let full = packet(16);
        input.write(&full).unwrap();
        assert_eq!(EVENTS.with(Cell::take), 123);
        DATA.with(|v| {
            let bytes = &mut *v.get();
            assert_eq!(&bytes[..16], full.bytes.as_slice());
            assert_eq!(&bytes[16..], &[0xab; 16]);
            bytes.fill(0xcd);
        });
        input.coherent = true;
        let short = packet(8);
        input.write(&short).unwrap();
        assert_eq!(EVENTS.with(Cell::take), 13);
        DATA.with(|v| {
            let bytes = &*v.get();
            assert_eq!(&bytes[..8], short.bytes.as_slice());
            assert_eq!(&bytes[8..], &[0xcd; 24]);
        });
        input.coherent = false;
        NULL.with(|v| v.set(true));
        assert!(input.write(&short).is_err());
        assert_eq!(EVENTS.with(Cell::take), 13);
    }
}
