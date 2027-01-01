// SPDX-License-Identifier: MIT
//! Exercise the real two texture uploads on software Vulkan. Only buffer
//! memory selection is simulated. The guest log gives heap and flags, not
//! the allowed buffer mask or the error, which we inject here.
use super::*;
use crate::Gl;
extern crate std;
use core::cell::Cell;

std::thread_local! {
    static ATTEMPTS: Cell<u32> = const { Cell::new(0) };
    static REAL: Cell<Option<vk::PFN_vkAllocateMemory>> = const { Cell::new(None) };
    static REAL_NEED: Cell<Option<vk::PFN_vkGetBufferMemoryRequirements>> = const { Cell::new(None) };
}

unsafe extern "system" fn requirements(
    device: vk::Device, buffer: vk::Buffer, out: *mut vk::MemoryRequirements,
) {
    REAL_NEED.get().unwrap()(device, buffer, out);
    (*out).memory_type_bits = 0x1f;
}

unsafe extern "system" fn allocate_memory(
    device: vk::Device, info: *const vk::MemoryAllocateInfo<'_>,
    callbacks: *const vk::AllocationCallbacks<'_>, out: *mut vk::DeviceMemory,
) -> vk::Result {
    let mut request = *info;
    ATTEMPTS.set(ATTEMPTS.get() | (1 << request.memory_type_index));
    if request.memory_type_index == 4 {
        return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    }
    request.memory_type_index = 0;
    REAL.get().unwrap()(device, &request, callbacks, out)
}

#[test]
fn desktop_upload_retries_on_system_memory() {
    let mut gl = Gl::open(1, 1).unwrap();
    gl.resize(4, 2).unwrap();
    let card = &mut gl.card;
    // Forward to the single, coherent memory type of the software device.
    assert!(card.processor && card.kinds.memory_type_count == 1);
    assert!(card.kinds.memory_types[0].property_flags.contains(SHARED[1]));
    let d = &card.device;
    let mut table = d.fp_v1_0().clone();
    // Only this device uses these hooks, on this thread. The real image
    // allocations already fit in its initial 32 MiB pool.
    REAL.set(Some(table.allocate_memory));
    REAL_NEED.set(Some(table.get_buffer_memory_requirements));
    table.allocate_memory = allocate_memory;
    table.get_buffer_memory_requirements = requirements;
    card.device = ash::Device::from_parts_1_3(d.handle(), table, d.fp_v1_1().clone(),
        d.fp_v1_2().clone(), d.fp_v1_3().clone());
    card.kinds.memory_type_count = 5;
    for (i, (heap_index, flags)) in [(1, 0), (0, 1), (1, 6), (1, 14), (0, 7)].into_iter().enumerate() {
        card.kinds.memory_types[i] = vk::MemoryType { heap_index, property_flags: vk::MemoryPropertyFlags::from_raw(flags) };
    }
    let first = gl.upload(1, (4, 2), &[&[0xff406080; 8]]);
    let second = gl.upload(2, (4, 2), &[&[0x8000ff00; 8]]);
    gl.finish().unwrap();
    gl.close();
    assert!(first.unwrap() != 0 && second.unwrap() != 0);
    assert_eq!(ATTEMPTS.get(), (1 << 4) | (1 << 2));
}
