// SPDX-License-Identifier: MIT
//! Host-only Vulkan dispatch. No driver, GPU or decoded picture is involved.
extern crate std;
mod images;
mod input;
mod parameters;
use ash::vk::{self, Handle};
use core::{
    cell::RefCell,
    ffi::{c_char, CStr},
    mem,
};
use std::string::String;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    Cpu,
    Extension,
    Queue,
    Caps,
    Format,
    Session,
    MissingParameterDestroy,
    ParameterFailure,
    NullParameters,
    Empty,
    Incompatible,
    Duplicate,
    Allocate,
    Bind,
    Distinct,
    Layers,
    ImageBind,
    SecondView,
    Map,
    Flush,
    OffsetAlignment,
    SizeAlignment,
    AvcUpdate,
    AvcUpdateFailure,
    HevcUpdate { profile: crate::Profile, fail: bool },
    Sequence(crate::Profile),
    BelowMin,
    AboveMax,
    Ready,
}

std::thread_local! {
    static STATE: RefCell<(Case, String)> = const { RefCell::new((Case::Ready, String::new())) };
}

fn event(c: char) -> Case {
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.1.push(c);
        state.0
    })
}

type Alloc = *const vk::AllocationCallbacks<'static>;

unsafe extern "system" fn instance(
    _: *const vk::InstanceCreateInfo,
    _: Alloc,
    out: *mut vk::Instance,
) -> vk::Result {
    event('I');
    *out = vk::Instance::from_raw(1);
    vk::Result::SUCCESS
}
unsafe extern "system" fn drop_instance(_: vk::Instance, _: Alloc) {
    event('i');
}

unsafe extern "system" fn devices(
    _: vk::Instance,
    count: *mut u32,
    out: *mut vk::PhysicalDevice,
) -> vk::Result {
    if !out.is_null() && *count > 0 {
        *out = vk::PhysicalDevice::from_raw(2);
    }
    *count = 1;
    vk::Result::SUCCESS
}

unsafe extern "system" fn properties(
    _: vk::PhysicalDevice,
    out: *mut vk::PhysicalDeviceProperties,
) {
    out.write(vk::PhysicalDeviceProperties {
        api_version: vk::API_VERSION_1_3,
        device_type: if event('P') == Case::Cpu {
            vk::PhysicalDeviceType::CPU
        } else {
            vk::PhysicalDeviceType::DISCRETE_GPU
        },
        ..Default::default()
    });
}

unsafe extern "system" fn extensions(
    _: vk::PhysicalDevice,
    _: *const c_char,
    count: *mut u32,
    out: *mut vk::ExtensionProperties,
) -> vk::Result {
    let names = [
        vk::KHR_VIDEO_QUEUE_NAME,
        vk::KHR_VIDEO_DECODE_QUEUE_NAME,
        vk::KHR_VIDEO_DECODE_H264_NAME,
        vk::KHR_VIDEO_DECODE_H265_NAME,
    ];
    let available = if event('E') == Case::Extension {
        &names[1..]
    } else {
        &names[..]
    };
    if !out.is_null() {
        for (i, name) in available.iter().take(*count as usize).enumerate() {
            out.add(i).write(
                vk::ExtensionProperties::default()
                    .extension_name(name)
                    .unwrap(),
            );
        }
    }
    *count = available.len() as u32;
    vk::Result::SUCCESS
}

unsafe extern "system" fn queues(
    _: vk::PhysicalDevice,
    count: *mut u32,
    out: *mut vk::QueueFamilyProperties2,
) {
    let available = event('Q') != Case::Queue;
    if !out.is_null() {
        for i in 0..(*count).min(2) {
            let item = &mut *out.add(i as usize);
            item.queue_family_properties.queue_count = 1;
            item.queue_family_properties.queue_flags = vk::QueueFlags::GRAPHICS;
            if i == 1 && available {
                item.queue_family_properties.queue_flags = vk::QueueFlags::VIDEO_DECODE_KHR;
                let next = item.p_next.cast::<vk::QueueFamilyVideoPropertiesKHR>();
                if !next.is_null()
                    && (*next).s_type == vk::StructureType::QUEUE_FAMILY_VIDEO_PROPERTIES_KHR
                {
                    (*next).video_codec_operations = vk::VideoCodecOperationFlagsKHR::DECODE_H264
                        | vk::VideoCodecOperationFlagsKHR::DECODE_H265;
                }
            }
        }
    }
    *count = 2;
}

fn expected_extent() -> vk::Extent2D {
    STATE.with(|s| match s.borrow().0 {
        Case::AvcUpdate | Case::AvcUpdateFailure | Case::HevcUpdate { .. } | Case::Sequence(_) => {
            vk::Extent2D {
                width: 128,
                height: 96,
            }
        }
        _ => vk::Extent2D {
            width: 1920,
            height: 1088,
        },
    })
}

fn matches_profile(case: Case, p: &vk::VideoProfileInfoKHR) -> bool {
    use crate::Profile::*;
    use vk::{VideoCodecOperationFlagsKHR as Codec, VideoComponentBitDepthFlagsKHR as Bits};
    let (codec, depth) = match case {
        Case::AvcUpdate | Case::AvcUpdateFailure | Case::Sequence(AvcHigh) => {
            (Codec::DECODE_H264, Bits::TYPE_8)
        }
        Case::HevcUpdate {
            profile: HevcMain, ..
        }
        | Case::Sequence(HevcMain) => (Codec::DECODE_H265, Bits::TYPE_8),
        Case::HevcUpdate {
            profile: HevcMain10,
            ..
        }
        | Case::Sequence(HevcMain10) => (Codec::DECODE_H265, Bits::TYPE_10),
        _ => return true,
    };
    p.video_codec_operation == codec && p.luma_bit_depth == depth && p.chroma_bit_depth == depth
}

unsafe extern "system" fn capabilities(
    _: vk::PhysicalDevice,
    profile: *const vk::VideoProfileInfoKHR,
    out: *mut vk::VideoCapabilitiesKHR,
) -> vk::Result {
    images::profile(&*profile);
    input::profile(&*profile);
    let mode = event('C');
    if mode == Case::Caps || !matches_profile(mode, &*profile) {
        return vk::Result::ERROR_FEATURE_NOT_PRESENT;
    }
    (*out).max_coded_extent = vk::Extent2D {
        width: 1920,
        height: 1088,
    };
    match mode {
        Case::BelowMin => {
            (*out).min_coded_extent = vk::Extent2D {
                width: 144,
                height: 64,
            }
        }
        Case::AboveMax => {
            (*out).max_coded_extent = vk::Extent2D {
                width: 1920,
                height: 80,
            }
        }
        _ => {}
    }
    (*out).min_bitstream_buffer_offset_alignment =
        if mode == Case::OffsetAlignment { 0 } else { 3 };
    (*out).min_bitstream_buffer_size_alignment = if mode == Case::SizeAlignment { 0 } else { 128 };
    (*out).max_dpb_slots = images::layers(7);
    (*out).max_active_reference_pictures = (*out).max_dpb_slots - 1;
    let mut node = (*out).p_next.cast::<vk::BaseOutStructure>();
    while !node.is_null() {
        if (*node).s_type == vk::StructureType::VIDEO_DECODE_CAPABILITIES_KHR {
            (*node.cast::<vk::VideoDecodeCapabilitiesKHR>()).flags =
                if matches!(mode, Case::Distinct | Case::SecondView) {
                    vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_DISTINCT
                } else {
                    vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_COINCIDE
                };
        }
        node = (*node).p_next;
    }
    vk::Result::SUCCESS
}

unsafe extern "system" fn formats(
    _: vk::PhysicalDevice,
    _: *const vk::PhysicalDeviceVideoFormatInfoKHR,
    count: *mut u32,
    out: *mut vk::VideoFormatPropertiesKHR,
) -> vk::Result {
    if event('F') == Case::Format {
        return vk::Result::ERROR_FORMAT_NOT_SUPPORTED;
    }
    let choices = [
        vk::Format::G8_B8R8_2PLANE_420_UNORM,
        vk::Format::G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16,
    ];
    if !out.is_null() {
        for (i, format) in choices.into_iter().take(*count as usize).enumerate() {
            let item = &mut *out.add(i);
            item.format = format;
            item.image_create_flags = vk::ImageCreateFlags::MUTABLE_FORMAT;
            item.image_type = vk::ImageType::TYPE_2D;
            item.image_tiling = vk::ImageTiling::OPTIMAL;
            item.image_usage_flags = vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR
                | vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR
                | vk::ImageUsageFlags::TRANSFER_SRC;
        }
    }
    *count = 2;
    vk::Result::SUCCESS
}

unsafe extern "system" fn device(
    _: vk::PhysicalDevice,
    info: *const vk::DeviceCreateInfo,
    _: Alloc,
    out: *mut vk::Device,
) -> vk::Result {
    if (*info).queue_create_info_count != 1
        || (*(*info).p_queue_create_infos).queue_family_index != 1
    {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    event('D');
    *out = vk::Device::from_raw(3);
    vk::Result::SUCCESS
}
unsafe extern "system" fn drop_device(_: vk::Device, _: Alloc) {
    event('d');
}

unsafe extern "system" fn session(
    _: vk::Device,
    info: *const vk::VideoSessionCreateInfoKHR,
    _: Alloc,
    out: *mut vk::VideoSessionKHR,
) -> vk::Result {
    let case = event('S');
    if case == Case::Session
        || (*info).queue_family_index != 1
        || (*info).max_dpb_slots != images::layers(7)
        || (*info).max_active_reference_pictures + 1 != images::layers(7)
        || (*info).max_coded_extent != expected_extent()
        || (*info).p_video_profile.is_null()
        || !matches_profile(case, &*(*info).p_video_profile)
    {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    parameters::select((*(*info).p_video_profile).video_codec_operation);
    *out = vk::VideoSessionKHR::from_raw(4);
    vk::Result::SUCCESS
}
unsafe extern "system" fn drop_session(_: vk::Device, _: vk::VideoSessionKHR, _: Alloc) {
    event('s');
}

// Type 0 can back both requirements, but only the first can use local memory.
unsafe extern "system" fn memory_properties(
    _: vk::PhysicalDevice,
    out: *mut vk::PhysicalDeviceMemoryProperties,
) {
    let mut props = vk::PhysicalDeviceMemoryProperties::default();
    props.memory_type_count = 2;
    props.memory_types[0].property_flags = vk::MemoryPropertyFlags::HOST_VISIBLE;
    props.memory_types[1].property_flags = vk::MemoryPropertyFlags::DEVICE_LOCAL;
    props.memory_heap_count = 1;
    props.memory_heaps[0].size = 1 << 30;
    out.write(props);
}

unsafe extern "system" fn requirements(
    _: vk::Device,
    session: vk::VideoSessionKHR,
    count: *mut u32,
    out: *mut vk::VideoSessionMemoryRequirementsKHR,
) -> vk::Result {
    let case = event('R');
    if session.as_raw() != 4 {
        event('!');
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    if case == Case::Empty {
        *count = 0;
        return vk::Result::SUCCESS;
    }
    if !out.is_null() {
        let second = if case == Case::Duplicate { 3 } else { 11 };
        let bits = if case == Case::Incompatible { 4 } else { 1 };
        for (i, (index, size, mask)) in [(3, 4096, 3), (second, 8192, bits)]
            .into_iter()
            .take(*count as usize)
            .enumerate()
        {
            let item = &mut *out.add(i);
            item.memory_bind_index = index;
            item.memory_requirements = vk::MemoryRequirements {
                size,
                alignment: 256,
                memory_type_bits: mask,
            };
        }
    }
    *count = 2;
    vk::Result::SUCCESS
}

unsafe extern "system" fn allocate(
    _: vk::Device,
    info: *const vk::MemoryAllocateInfo,
    _: Alloc,
    out: *mut vk::DeviceMemory,
) -> vk::Result {
    if !(*info).p_next.is_null() {
        let d = &*(*info).p_next.cast::<vk::MemoryDedicatedAllocateInfo>();
        if !d.buffer.is_null() {
            return input::allocate(&*info, out);
        }
        return images::allocate(&*info, out);
    }
    let handle = match ((*info).allocation_size, (*info).memory_type_index) {
        (4096, 1) => {
            event('A');
            5
        }
        (8192, 0) => {
            if STATE.with(|s| s.borrow().0) == Case::Allocate {
                event('X');
                return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
            }
            event('B');
            6
        }
        _ => {
            event('!');
            return vk::Result::ERROR_INITIALIZATION_FAILED;
        }
    };
    *out = vk::DeviceMemory::from_raw(handle);
    vk::Result::SUCCESS
}

unsafe extern "system" fn free(_: vk::Device, memory: vk::DeviceMemory, _: Alloc) {
    event(match memory.as_raw() {
        5 => 'a',
        6 => 'b',
        17 => 'm',
        18 => 'n',
        19 => 'j',
        _ => '!',
    });
}

unsafe extern "system" fn bind(
    _: vk::Device,
    session: vk::VideoSessionKHR,
    count: u32,
    bindings: *const vk::BindVideoSessionMemoryInfoKHR,
) -> vk::Result {
    let mut seen = 0;
    if session.as_raw() == 4 && count == 2 && !bindings.is_null() {
        for b in core::slice::from_raw_parts(bindings, 2) {
            seen |= match (
                b.memory_bind_index,
                b.memory.as_raw(),
                b.memory_size,
                b.memory_offset,
            ) {
                (3, 5, 4096, 0) => 1,
                (11, 6, 8192, 0) => 2,
                _ => 0,
            };
        }
    }
    if seen != 3 {
        event('!');
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    if event('L') == Case::Bind {
        return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    }
    vk::Result::SUCCESS
}

unsafe extern "system" fn device_proc(
    _: vk::Device,
    name: *const c_char,
) -> vk::PFN_vkVoidFunction {
    proc(vk::Instance::null(), name)
}

unsafe extern "system" fn proc(_: vk::Instance, name: *const c_char) -> vk::PFN_vkVoidFunction {
    let address = match CStr::from_ptr(name).to_bytes() {
        b"vkCreateInstance" => instance as *const (),
        b"vkDestroyInstance" => drop_instance as *const (),
        b"vkEnumeratePhysicalDevices" => devices as *const (),
        b"vkGetPhysicalDeviceProperties" => properties as *const (),
        b"vkEnumerateDeviceExtensionProperties" => extensions as *const (),
        b"vkGetPhysicalDeviceQueueFamilyProperties2" => queues as *const (),
        b"vkGetPhysicalDeviceVideoCapabilitiesKHR" => capabilities as *const (),
        b"vkGetPhysicalDeviceVideoFormatPropertiesKHR" => formats as *const (),
        b"vkGetPhysicalDeviceMemoryProperties" => memory_properties as *const (),
        b"vkGetVideoSessionMemoryRequirementsKHR" => requirements as *const (),
        b"vkAllocateMemory" => allocate as *const (),
        b"vkFreeMemory" => free as *const (),
        b"vkBindVideoSessionMemoryKHR" => bind as *const (),
        b"vkGetPhysicalDeviceImageFormatProperties2" => images::limits as *const (),
        b"vkCreateImage" => images::create as *const (),
        b"vkGetImageMemoryRequirements" => images::requirements as *const (),
        b"vkBindImageMemory" => images::bind as *const (),
        b"vkCreateImageView" => images::view as *const (),
        b"vkDestroyImageView" => images::drop_view as *const (),
        b"vkDestroyImage" => images::drop_image as *const (),
        b"vkCreateBuffer" => input::create as *const (),
        b"vkGetBufferMemoryRequirements" => input::requirements as *const (),
        b"vkBindBufferMemory" => input::bind as *const (),
        b"vkMapMemory" => input::map as *const (),
        b"vkFlushMappedMemoryRanges" => input::flush as *const (),
        b"vkUnmapMemory" => input::unmap as *const (),
        b"vkDestroyBuffer" => input::destroy as *const (),
        b"vkCreateDevice" => device as *const (),
        b"vkGetDeviceProcAddr" => device_proc as *const (),
        b"vkDestroyDevice" => drop_device as *const (),
        b"vkUpdateVideoSessionParametersKHR" => parameters::update as *const (),
        b"vkCreateVideoSessionParametersKHR" => parameters::create as *const (),
        b"vkDestroyVideoSessionParametersKHR" => {
            if STATE.with(|s| s.borrow().0 == Case::MissingParameterDestroy) {
                return None;
            }
            parameters::destroy as *const ()
        }
        b"vkCreateVideoSessionKHR" => session as *const (),
        b"vkDestroyVideoSessionKHR" => drop_session as *const (),
        _ => return None,
    };
    Some(mem::transmute::<*const (), unsafe extern "system" fn()>(
        address,
    ))
}

#[test]
fn discovery_and_release() {
    for case in [
        Case::Cpu,
        Case::Extension,
        Case::Queue,
        Case::Caps,
        Case::Format,
        Case::Session,
        Case::MissingParameterDestroy,
        Case::ParameterFailure,
        Case::NullParameters,
        Case::Empty,
        Case::Incompatible,
        Case::Duplicate,
        Case::Allocate,
        Case::Bind,
        Case::Distinct,
        Case::Layers,
        Case::ImageBind,
        Case::SecondView,
        Case::Map,
        Case::Flush,
        Case::OffsetAlignment,
        Case::SizeAlignment,
        Case::Ready,
    ] {
        STATE.with(|s| *s.borrow_mut() = (case, String::new()));
        let entry = unsafe {
            ash::Entry::from_static_fn(ash::StaticFn {
                get_instance_proc_addr: proc,
            })
        };
        let mut seen = [0; 3];
        super::inspect(&entry, |_, profile, result| {
            seen[match profile {
                super::Profile::AvcHigh => 0,
                super::Profile::HevcMain => 1,
                super::Profile::HevcMain10 => 2,
            }] += 1;
            match case {
                Case::Ready | Case::Empty | Case::Distinct => assert_eq!(result, Ok(1)),
                Case::MissingParameterDestroy => {
                    assert_eq!(result, Err("missing video session command"))
                }
                Case::ParameterFailure => {
                    assert_eq!(result, Err("vkCreateVideoSessionParametersKHR failed"))
                }
                Case::NullParameters => {
                    assert_eq!(result, Err("missing video session parameters handle"))
                }
                _ => assert!(result.is_err(), "{case:?}"),
            }
        })
        .unwrap();
        assert_eq!(seen, [1; 3], "{case:?}");
        let events = STATE.with(|s| s.borrow().1.clone());
        // A/B allocate, X fails the second allocation, L binds both.
        // Destroy the session (s) before freeing memory (b/a) and device (d).
        // < and > record parameter creation and destruction around the images.
        // H/M/T/V create, allocate, bind and view the DPB. O/N/U/W do
        // the same for separate output. Lowercase records destruction.
        // Y/J/Z create, allocate and bind the input. K/f/k map, flush and unmap.
        let resources = resource_events(&events);
        let per_profile = match case {
            Case::Ready => "DSRRABL < HMTV YJZKfkyj vhm > sbad",
            Case::Map => "DSRRABL < HMTV YJZKyj vhm > sbad",
            Case::Flush => "DSRRABL < HMTV YJZKfkyj vhm > sbad",
            Case::Distinct => "DSRRABL < HMTV ONUW YJZKfkyj won vhm > sbad",
            Case::SecondView => "DSRRABL < HMTV ONUW on vhm > sbad",
            Case::ImageBind => "DSRRABL < HMT hm > sbad",
            Case::Bind => "DSRRABLsbad",
            Case::Allocate => "DSRRAXsad",
            Case::Duplicate | Case::Incompatible => "DSRRsd",
            Case::Empty => "DSR < HMTV YJZKfkyj vhm > sd",
            Case::Session => "DSd",
            Case::MissingParameterDestroy => "Dd",
            Case::ParameterFailure | Case::NullParameters => "DSRRABL < sbad",
            _ => "",
        };
        let expected = std::format!("I{}i", per_profile.replace(' ', "").repeat(3));
        assert_eq!(resources, expected, "{case:?} {events}");
        match case {
            Case::Cpu | Case::Extension | Case::Queue => assert!(!events.contains('C')),
            Case::Caps => assert!(events.contains('C') && !events.contains('F')),
            Case::Format => assert!(events.contains('F')),
            Case::OffsetAlignment | Case::SizeAlignment => {
                assert_eq!(events.matches('C').count(), 3)
            }
            Case::Layers => assert_eq!(events.matches('G').count(), 3),
            _ => {}
        }
    }
}

#[test]
fn single_sequence_uses_coded_extent_and_profile_before_allocating() {
    use crate::{sequence::Sequence, Profile::*};
    let entry = unsafe {
        ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: proc,
        })
    };
    for profile in [AvcHigh, HevcMain, HevcMain10] {
        let sequence = Sequence {
            profile,
            id: 1,
            vps_id: (profile != AvcHigh).then_some(0),
            coded_width: 128,
            coded_height: 96,
            left: 0,
            top: 0,
            width: 126,
            height: 94,
            bit_depth: if profile == HevcMain10 { 10 } else { 8 },
            min_block_size: if profile == AvcHigh { 16 } else { 8 },
        };
        let odd = Sequence {
            coded_height: 95,
            ..sequence
        };
        assert_eq!(
            super::inspect_sequences(&entry, &[odd], |_, _, _| panic!("unexpected adapter")),
            Err("invalid coded alignment")
        );
        for case in [Case::Sequence(profile), Case::BelowMin, Case::AboveMax] {
            STATE.with(|s| *s.borrow_mut() = (case, String::new()));
            let success = matches!(case, Case::Sequence(_));
            let mut reports = 0;
            super::inspect_sequences(&entry, &[sequence], |_, selected, result| {
                reports += 1;
                assert_eq!(selected, profile);
                let expected = if success {
                    Ok(1)
                } else {
                    Err("extent or reference limits")
                };
                assert_eq!(result, expected, "{case:?}");
            })
            .unwrap();
            assert_eq!(reports, 1);
            let events = STATE.with(|s| s.borrow().1.clone());
            assert_eq!(events.matches('C').count(), 1);
            let resources: String = events
                .chars()
                .filter(|c| "IiDdSs<+>Hh!".contains(*c))
                .collect();
            assert_eq!(
                resources,
                if success { "IDS<Hh>sdi" } else { "Ii" },
                "{case:?} {events}"
            );
        }
    }
}

fn resource_events(events: &str) -> String {
    events
        .chars()
        .filter(|c| "IiDdSs<+>RABXLab!HMTVvhmONUWwonYJZKfkyj".contains(*c))
        .collect()
}

#[test]
fn avc_update_precedes_images_and_releases_parameters_on_failure() {
    let entry = unsafe {
        ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: proc,
        })
    };
    let parameters = crate::sequence::tests::avc_parameters();
    for case in [Case::AvcUpdate, Case::AvcUpdateFailure] {
        STATE.with(|s| *s.borrow_mut() = (case, String::new()));
        let mut reports = 0;
        super::inspect_avc(&entry, &parameters, |_, profile, result| {
            reports += 1;
            assert_eq!(profile, crate::Profile::AvcHigh);
            if case == Case::AvcUpdate {
                assert_eq!(result, Ok(1));
            } else {
                assert_eq!(result, Err("vkUpdateVideoSessionParametersKHR failed"));
            }
        })
        .unwrap();
        assert_eq!(reports, 1);
        check_update_events(case, case == Case::AvcUpdate);
    }
}

fn check_update_events(case: Case, success: bool) {
    let events = STATE.with(|s| s.borrow().1.clone());
    // Exactly one update (+) after creation (<), before any images (H).
    let expected = if success {
        "IDSRRABL<+HMTVYJZKfkyjvhm>sbadi"
    } else {
        "IDSRRABL<+>sbadi"
    };
    assert_eq!(resource_events(&events), expected, "{case:?} {events}");
}

#[test]
fn hevc_update_links_all_three_records_before_images() {
    let entry = unsafe {
        ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: proc,
        })
    };
    for profile in [crate::Profile::HevcMain, crate::Profile::HevcMain10] {
        let parameters = crate::sequence::tests::hevc_parameters(profile);
        for fail in [false, true] {
            let case = Case::HevcUpdate { profile, fail };
            STATE.with(|s| *s.borrow_mut() = (case, String::new()));
            let mut reports = 0;
            super::inspect_hevc(&entry, &parameters, |_, reported, result| {
                reports += 1;
                assert_eq!(reported, profile);
                if fail {
                    assert_eq!(result, Err("vkUpdateVideoSessionParametersKHR failed"));
                } else {
                    assert_eq!(result, Ok(1));
                }
            })
            .unwrap();
            assert_eq!(reports, 1);
            check_update_events(case, !fail);
        }
    }
}
