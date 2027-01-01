// SPDX-License-Identifier: MIT
//! Noncoherent mock staging allocation, with copy completion at fence wait.
use super::*;
use core::cell::UnsafeCell;

const SIZE: usize = 128 * 96 * 3 / 2;
const PIXEL: u8 = 0x37;
const BLOCK: u64 = 88;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    Timeout,
    MissingCopy,
    Invalidate,
}

std::thread_local! {
    static DATA: UnsafeCell<[u8; SIZE]> = const { UnsafeCell::new([0; SIZE]) };
    static FAULT: Cell<Fault> = const { Cell::new(Fault::None) };
}

unsafe extern "system" fn create_buffer(
    _: vk::Device,
    info: *const vk::BufferCreateInfo,
    _: *const vk::AllocationCallbacks,
    out: *mut vk::Buffer,
) -> vk::Result {
    check(
        "buffer",
        (*info).size == SIZE as u64 && (*info).usage == vk::BufferUsageFlags::TRANSFER_DST,
    );
    *out = vk::Buffer::from_raw(STAGING);
    vk::Result::SUCCESS
}
unsafe extern "system" fn requirements(
    _: vk::Device,
    b: vk::Buffer,
    out: *mut vk::MemoryRequirements,
) {
    check("requirements", b.as_raw() == STAGING);
    *out = vk::MemoryRequirements {
        size: SIZE as u64,
        alignment: 256,
        memory_type_bits: 1,
    };
}
unsafe extern "system" fn allocate(
    _: vk::Device,
    info: *const vk::MemoryAllocateInfo,
    _: *const vk::AllocationCallbacks,
    out: *mut vk::DeviceMemory,
) -> vk::Result {
    let info = &*info;
    check(
        "allocate",
        info.allocation_size == SIZE as u64
            && info.memory_type_index == 0
            && info
                .p_next
                .cast::<vk::MemoryDedicatedAllocateInfo>()
                .as_ref()
                .is_some_and(|d| d.buffer.as_raw() == STAGING),
    );
    *out = vk::DeviceMemory::from_raw(BLOCK);
    vk::Result::SUCCESS
}
unsafe extern "system" fn bind(
    _: vk::Device,
    b: vk::Buffer,
    m: vk::DeviceMemory,
    offset: u64,
) -> vk::Result {
    check(
        "bind",
        b.as_raw() == STAGING && m.as_raw() == BLOCK && offset == 0,
    );
    vk::Result::SUCCESS
}
unsafe extern "system" fn map(
    _: vk::Device,
    m: vk::DeviceMemory,
    offset: u64,
    size: u64,
    flags: vk::MemoryMapFlags,
    out: *mut *mut c_void,
) -> vk::Result {
    check(
        "map",
        m.as_raw() == BLOCK && offset == 0 && size == vk::WHOLE_SIZE && flags.is_empty(),
    );
    *out = DATA.with(|v| v.get().cast());
    vk::Result::SUCCESS
}
unsafe extern "system" fn unmap(_: vk::Device, m: vk::DeviceMemory) {
    check("unmap", m.as_raw() == BLOCK);
}
unsafe fn valid(count: u32, ranges: *const vk::MappedMemoryRange) -> bool {
    count == 1
        && ranges.as_ref().is_some_and(|r| {
            r.memory.as_raw() == BLOCK && r.offset == 0 && r.size == vk::WHOLE_SIZE
        })
}
unsafe extern "system" fn flush(
    _: vk::Device,
    count: u32,
    ranges: *const vk::MappedMemoryRange,
) -> vk::Result {
    check("flush", valid(count, ranges));
    vk::Result::SUCCESS
}
unsafe extern "system" fn invalidate(
    _: vk::Device,
    count: u32,
    ranges: *const vk::MappedMemoryRange,
) -> vk::Result {
    check("invalidate", valid(count, ranges));
    if FAULT.with(Cell::get) == Fault::Invalidate && INTER.with(Cell::get) == Some(true) {
        vk::Result::ERROR_MEMORY_MAP_FAILED
    } else {
        vk::Result::SUCCESS
    }
}
unsafe extern "system" fn destroy_buffer(
    _: vk::Device,
    b: vk::Buffer,
    _: *const vk::AllocationCallbacks,
) {
    check("destroy buffer", b.as_raw() == STAGING);
}
unsafe extern "system" fn free(
    _: vk::Device,
    m: vk::DeviceMemory,
    _: *const vk::AllocationCallbacks,
) {
    check("free", m.as_raw() == BLOCK);
}
unsafe extern "system" fn complete(
    dev: vk::Device,
    count: u32,
    fences: *const vk::Fence,
    all: vk::Bool32,
    timeout: u64,
) -> vk::Result {
    let result = wait(dev, count, fences, all, timeout);
    if result == vk::Result::SUCCESS {
        let second = INTER.with(Cell::get) == Some(true);
        DATA.with(|v| {
            let bytes = &mut *v.get();
            if second {
                check("poisoned", bytes[0] != PIXEL);
            }
            if !second || FAULT.with(Cell::get) != Fault::MissingCopy {
                bytes.fill(PIXEL);
            }
        });
    }
    result
}
fn resolve(name: &CStr) -> *const c_void {
    match name.to_bytes() {
        b"vkCreateBuffer" => create_buffer as *const c_void,
        b"vkGetBufferMemoryRequirements" => requirements as *const c_void,
        b"vkAllocateMemory" => allocate as *const c_void,
        b"vkBindBufferMemory" => bind as *const c_void,
        b"vkMapMemory" => map as *const c_void,
        b"vkUnmapMemory" => unmap as *const c_void,
        b"vkFlushMappedMemoryRanges" => flush as *const c_void,
        b"vkInvalidateMappedMemoryRanges" => invalidate as *const c_void,
        b"vkDestroyBuffer" => destroy_buffer as *const c_void,
        b"vkFreeMemory" => free as *const c_void,
        b"vkWaitForFences" => complete as *const c_void,
        _ => dispatch(name),
    }
}
fn take() -> Vec<&'static str> {
    LOG.with(|log| mem::take(&mut *log.borrow_mut()))
}
fn run(fault: Fault) {
    FAULT.with(|v| v.set(fault));
    CASE.with(|v| {
        v.set(if fault == Fault::Timeout {
            Case::Timeout
        } else {
            Case::Success
        })
    });
    let instance = unsafe { ash::Instance::load_with(resolve, vk::Instance::from_raw(4)) };
    let device = unsafe { ash::Device::load_with(resolve, vk::Device::from_raw(5)) };
    let mut memory = vk::PhysicalDeviceMemoryProperties::default();
    memory.memory_heap_count = 1;
    memory.memory_heaps[0].size = 1 << 20;
    memory.memory_type_count = 1;
    memory.memory_types[0].property_flags = vk::MemoryPropertyFlags::HOST_VISIBLE;
    let (mut r, layout) = fixture();
    r.staging = vk::Buffer::null();
    let planar = std::vec![PIXEL; 126 * 94 * 3];
    let mut comparison =
        unsafe { crate::HevcComparison::new(&device, &memory, &layout, &[0, 1], &planar) }.unwrap();
    assert_eq!(
        take(),
        [
            "buffer",
            "requirements",
            "allocate",
            "bind",
            "map",
            "flush",
            "unmap"
        ]
    );
    assert!(!comparison.pending());
    let timeout = fault == Fault::Timeout;
    for (i, plan) in crate::sequence::test_plans().iter().enumerate() {
        let second = i == 1;
        INTER.with(|v| v.set(Some(second)));
        let result = unsafe {
            comparison.execute(
                &instance,
                vk::Queue::from_raw(6),
                Cmd::from_raw(1),
                &r,
                plan,
            )
        };
        INTER.with(|v| v.set(None));
        let calls = take();
        assert_eq!(
            result.is_ok(),
            !timeout && (!second || fault == Fault::None),
            "{fault:?} {calls:?}"
        );
        assert_eq!(comparison.pending(), timeout);
        assert_eq!(
            comparison.take_query(),
            (!timeout).then_some((0, Some(vk::QueryResultStatusKHR::COMPLETE.as_raw())))
        );
        assert_eq!(comparison.take_query(), None);
        if timeout && second {
            assert!(calls.is_empty(), "{calls:?}");
            continue;
        }
        let mut expected = std::vec!["map", "flush", "unmap", "start"];
        expected.extend(recording(second));
        expected.extend(["finish", "create", "submit", "wait"]);
        if !timeout {
            if second {
                expected.push("poisoned");
            }
            expected.extend(["destroy", "status", "map", "invalidate", "unmap"]);
        }
        assert_eq!(calls, expected);
    }
    let finished = comparison.finish();
    if fault == Fault::None {
        assert_eq!(finished, Ok(2));
    } else {
        assert!(finished.is_err());
    }
    let released = take();
    if timeout {
        assert!(released.is_empty(), "{released:?}");
    } else {
        assert_eq!(released, ["destroy buffer", "free"]);
    }
}

#[test]
fn identical_frames_still_require_a_fresh_copy() {
    run(Fault::None);
    run(Fault::MissingCopy);
}
#[test]
fn timeout_never_remaps_or_releases_in_flight_staging() {
    run(Fault::Timeout);
}
#[test]
fn invalidation_error_releases_mapping_and_rejects_clip() {
    run(Fault::Invalidate);
}
