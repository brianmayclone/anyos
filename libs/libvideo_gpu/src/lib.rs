// SPDX-License-Identifier: MIT
//! Vulkan Video session discovery and explicit frame and clip diagnostics.
//! Discovery never submits a bitstream or enables application playback.
#![no_std]
extern crate alloc;
use alloc::{vec, vec::Vec};
use ash::khr;
// Public video callbacks use these exact Vulkan ABI types.
pub use ash::{vk, Device, Instance};
use core::{ffi::CStr, ptr};

pub mod config;
mod decode;
pub use decode::serial::{AvcRecorder, HevcRecorder, HevcResources, VideoResources};
pub use decode::{
    decode_dxva_avc, verify_avc, verify_avc_clip, verify_dxva_avc, verify_hevc_clip,
    verify_hevc_clip_traced, verify_hevc_clip_with_limits, verify_idr, verify_idr_with_limits,
    AvcComparison, AvcQueue, HevcComparison, HevcQueue, Nv12Frame, Proof,
};
#[cfg(target_os = "none")]
pub use decode::{
    verify_native_avc, verify_native_avc_clip, verify_native_hevc_clip, verify_native_idr,
};
mod images;
mod input;
pub mod packet;
pub mod readback;
pub mod sequence;
mod session;

#[cfg(test)]
mod model;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    AvcHigh,
    HevcMain,
    HevcMain10,
}

#[derive(Clone, Copy)]
pub struct Adapter {
    pub vendor: u32,
    pub device: u32,
    pub api: u32,
}

/// Coded picture size and reference limits for one Vulkan Video profile.
/// The DPB slot count includes the reconstruction surface.
#[derive(Clone, Copy)]
pub struct VideoLimits {
    pub min: vk::Extent2D,
    pub max: vk::Extent2D,
    pub requested: vk::Extent2D,
    pub max_dpb_slots: u32,
    pub max_active: u32,
    pub slots: u32,
    pub active: u32,
}

fn check_limits(
    caps: &vk::VideoCapabilitiesKHR<'_>,
    requested: vk::Extent2D,
    slots: u32,
    active: u32,
    report: impl FnOnce(VideoLimits),
) -> Result<()> {
    let limits = VideoLimits {
        min: caps.min_coded_extent,
        max: caps.max_coded_extent,
        requested,
        max_dpb_slots: caps.max_dpb_slots,
        max_active: caps.max_active_reference_pictures,
        slots,
        active,
    };
    report(limits);
    if requested.width == 0
        || requested.height == 0
        || requested.width < limits.min.width
        || requested.height < limits.min.height
        || requested.width > limits.max.width
        || requested.height > limits.max.height
        || slots > limits.max_dpb_slots
        || active > limits.max_active
    {
        return Err("extent or reference limits");
    }
    Ok(())
}

#[test]
fn reports_profile_and_request_even_when_limits_reject_the_picture() {
    let min = vk::Extent2D {
        width: 128,
        height: 96,
    };
    let max = vk::Extent2D {
        width: 1920,
        height: 1088,
    };
    let caps = vk::VideoCapabilitiesKHR::default()
        .min_coded_extent(min)
        .max_coded_extent(max)
        .max_dpb_slots(5)
        .max_active_reference_pictures(3);
    let small = vk::Extent2D {
        width: 96,
        height: 96,
    };
    for (requested, slots, active, fits) in [
        (min, 4, 3, true),
        (max, 5, 4, false),
        (max, 6, 3, false),
        (small, 4, 3, false),
    ] {
        let mut reported = false;
        let result = check_limits(&caps, requested, slots, active, |r| {
            assert!(r.min == min && r.max == max && r.requested == requested);
            assert_eq!((r.max_dpb_slots, r.max_active), (5, 3));
            assert_eq!((r.slots, r.active), (slots, active));
            reported = true;
        });
        assert!(reported);
        assert_eq!(result.is_ok(), fits);
    }
}

type Result<T> = core::result::Result<T, &'static str>;

#[cfg(target_os = "none")]
fn loader() -> Result<ash::Entry> {
    let get = libvulkan_client::open().ok_or("no Vulkan loader")?;
    // SAFETY: libvulkan_client keeps the library open for the process.
    let entry = unsafe {
        ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: core::mem::transmute::<
                libvulkan_client::GetInstanceProcAddr,
                vk::PFN_vkGetInstanceProcAddr,
            >(get),
        })
    };
    Ok(entry)
}

#[cfg(target_os = "none")]
pub fn probe(report: impl FnMut(Adapter, Profile, Result<u32>)) -> Result<()> {
    inspect(&loader()?, report)
}

#[cfg(target_os = "none")]
pub fn probe_sequences(
    sequences: &[sequence::Sequence],
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    inspect_sequences(&loader()?, sequences, report)
}

/// One diagnostic session per adapter and profile. Ok(family) only means
/// that session setup and a synthetic input upload succeeded. No frame has been decoded.
pub fn inspect(
    entry: &ash::Entry,
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    let profiles = [Profile::AvcHigh, Profile::HevcMain, Profile::HevcMain10];
    inspect_requests(
        entry,
        profiles.into_iter().map(|p| {
            (
                p,
                vk::Extent2D {
                    width: 1920,
                    height: 1088,
                },
            )
        }),
        None,
        report,
    )
}

/// Probe the coded size of each parsed sequence in input order. The upload
/// remains synthetic. No parameter sets or slices are sent to the device.
pub fn inspect_sequences(
    entry: &ash::Entry,
    sequences: &[sequence::Sequence],
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    // Sequence fields are public. Recheck alignment even for callers that
    // did not obtain their dimensions from the SPS parser.
    for s in sequences {
        let block = s.min_block_size;
        if !matches!(block, 8 | 16 | 32 | 64)
            || (s.profile == Profile::AvcHigh && block != 16)
            || (s.coded_width | s.coded_height) & (block - 1) != 0
        {
            return Err("invalid coded alignment");
        }
    }
    let requests = sequences.iter().map(|s| {
        (
            s.profile,
            vk::Extent2D {
                width: s.coded_width,
                height: s.coded_height,
            },
        )
    });
    inspect_requests(entry, requests, None, report)
}

#[cfg(target_os = "none")]
pub fn probe_avc(
    parameters: &sequence::AvcParameters,
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    inspect_avc(&loader()?, parameters, report)
}

/// Load the selected pair into a fresh session. The input upload remains
/// synthetic and no commands are submitted to a decode queue.
pub fn inspect_avc(
    entry: &ash::Entry,
    parameters: &sequence::AvcParameters,
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    let seq = parameters.sequence;
    let extent = vk::Extent2D {
        width: seq.coded_width,
        height: seq.coded_height,
    };
    inspect_requests(
        entry,
        core::iter::once((Profile::AvcHigh, extent)),
        Some(Parameters::Avc(parameters)),
        report,
    )
}

#[derive(Clone, Copy)]
enum Parameters<'a> {
    Avc(&'a sequence::AvcParameters),
    Hevc(&'a sequence::HevcParameters),
}

#[cfg(target_os = "none")]
pub fn probe_hevc(
    parameters: &sequence::HevcParameters,
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    inspect_hevc(&loader()?, parameters, report)
}

/// Load one linked VPS/SPS/PPS triple. No picture is submitted.
pub fn inspect_hevc(
    entry: &ash::Entry,
    parameters: &sequence::HevcParameters,
    report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    let seq = parameters.sequence();
    let extent = vk::Extent2D {
        width: seq.coded_width,
        height: seq.coded_height,
    };
    inspect_requests(
        entry,
        core::iter::once((seq.profile, extent)),
        Some(Parameters::Hevc(parameters)),
        report,
    )
}

fn inspect_requests(
    entry: &ash::Entry,
    requests: impl Iterator<Item = (Profile, vk::Extent2D)> + Clone,
    parameters: Option<Parameters<'_>>,
    mut report: impl FnMut(Adapter, Profile, Result<u32>),
) -> Result<()> {
    let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
    unsafe {
        let instance = entry
            .create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app),
                None,
            )
            .map_err(|_| "vkCreateInstance failed")?;
        let devices = instance
            .enumerate_physical_devices()
            .map_err(|_| "enumeration failed");
        if let Ok(cards) = &devices {
            for &card in cards {
                let p = instance.get_physical_device_properties(card);
                let adapter = Adapter {
                    vendor: p.vendor_id,
                    device: p.device_id,
                    api: p.api_version,
                };
                for (profile, extent) in requests.clone() {
                    let result = if matches!(
                        p.device_type,
                        vk::PhysicalDeviceType::DISCRETE_GPU
                            | vk::PhysicalDeviceType::INTEGRATED_GPU
                    ) {
                        check(
                            entry,
                            &instance,
                            card,
                            p.api_version,
                            profile,
                            extent,
                            parameters,
                            None,
                        )
                    } else {
                        Err("not an integrated or discrete GPU")
                    };
                    report(adapter, profile, result);
                }
            }
        }
        instance.destroy_instance(None);
        devices.map(|_| ())
    }
}

unsafe fn check(
    entry: &ash::Entry,
    instance: &ash::Instance,
    card: vk::PhysicalDevice,
    api: u32,
    codec: Profile,
    extent: vk::Extent2D,
    parameters: Option<Parameters<'_>>,
    frame: Option<&mut decode::Frame<'_>>,
) -> Result<u32> {
    if api < vk::API_VERSION_1_1 {
        return Err("Vulkan 1.1 required");
    }
    let extensions = instance
        .enumerate_device_extension_properties(card)
        .map_err(|_| "cannot read extensions")?;
    let avc = codec == Profile::AvcHigh;
    let mut names = vec![
        khr::video_queue::NAME,
        khr::video_decode_queue::NAME,
        if avc {
            khr::video_decode_h264::NAME
        } else {
            khr::video_decode_h265::NAME
        },
    ];
    if api < vk::API_VERSION_1_3 {
        names.push(khr::synchronization2::NAME);
    }
    for &name in &names {
        if !extensions
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(name))
        {
            return Err(name.to_str().unwrap_or("missing extension"));
        }
    }
    for name in [
        c"vkGetPhysicalDeviceImageFormatProperties2",
        c"vkGetPhysicalDeviceMemoryProperties",
        c"vkGetPhysicalDeviceQueueFamilyProperties2",
        c"vkGetPhysicalDeviceVideoCapabilitiesKHR",
        c"vkGetPhysicalDeviceVideoFormatPropertiesKHR",
    ] {
        if entry
            .get_instance_proc_addr(instance.handle(), name.as_ptr())
            .is_none()
        {
            return Err("missing video query");
        }
    }
    let op = if avc {
        vk::VideoCodecOperationFlagsKHR::DECODE_H264
    } else {
        vk::VideoCodecOperationFlagsKHR::DECODE_H265
    };
    let count = instance.get_physical_device_queue_family_properties2_len(card);
    let mut video = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count];
    let mut status = vec![vk::QueueFamilyQueryResultStatusPropertiesKHR::default(); count];
    let mut props: Vec<_> = video
        .iter_mut()
        .zip(&mut status)
        .map(|(v, s)| {
            let base = vk::QueueFamilyProperties2::default();
            let base = if frame.is_some() {
                base.push_next(s)
            } else {
                base
            };
            base.push_next(v)
        })
        .collect();
    instance.get_physical_device_queue_family_properties2(card, &mut props);
    let queues: Vec<_> = props
        .into_iter()
        .map(|p| p.queue_family_properties)
        .collect();
    let family = queues
        .iter()
        .zip(video)
        .zip(status)
        .position(|((q, v), status)| {
            q.queue_count > 0
                && q.queue_flags.contains(vk::QueueFlags::VIDEO_DECODE_KHR)
                && v.video_codec_operations.contains(op)
                && (frame.is_none()
                    || (status.query_result_status_support == vk::TRUE
                        && q.queue_flags.intersects(
                            vk::QueueFlags::TRANSFER
                                | vk::QueueFlags::GRAPHICS
                                | vk::QueueFlags::COMPUTE,
                        )))
        })
        .ok_or("no codec decode queue")? as u32;

    let ten = codec == Profile::HevcMain10;
    let depth = if ten {
        vk::VideoComponentBitDepthFlagsKHR::TYPE_10
    } else {
        vk::VideoComponentBitDepthFlagsKHR::TYPE_8
    };
    let format = if ten {
        vk::Format::G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16
    } else {
        vk::Format::G8_B8R8_2PLANE_420_UNORM
    };
    let mut h264 = vk::VideoDecodeH264ProfileInfoKHR::default()
        .std_profile_idc(100)
        .picture_layout(vk::VideoDecodeH264PictureLayoutFlagsKHR::PROGRESSIVE);
    let mut h265 =
        vk::VideoDecodeH265ProfileInfoKHR::default().std_profile_idc(if ten { 2 } else { 1 });
    let base = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(op)
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(depth)
        .chroma_bit_depth(depth);
    let profile = if avc {
        base.push_next(&mut h264)
    } else {
        base.push_next(&mut h265)
    };
    let queries = khr::video_queue::Instance::new(entry, instance);
    let mut common = vk::VideoDecodeCapabilitiesKHR::default();
    let mut avc_caps = vk::VideoDecodeH264CapabilitiesKHR::default();
    let mut hevc_caps = vk::VideoDecodeH265CapabilitiesKHR::default();
    let caps = vk::VideoCapabilitiesKHR::default().push_next(&mut common);
    let mut caps = if avc {
        caps.push_next(&mut avc_caps)
    } else {
        caps.push_next(&mut hevc_caps)
    };
    (queries.fp().get_physical_device_video_capabilities_khr)(card, &profile, &mut caps)
        .result()
        .map_err(|_| "unsupported video profile")?;
    let active = match parameters {
        Some(Parameters::Avc(pair)) => {
            pair.with_records(|sps, _| u32::from(sps.max_num_ref_frames).max(1))
        }
        Some(Parameters::Hevc(triple)) => {
            u32::from(triple.dpb().max_dec_pic_buffering_minus1[0]).max(1)
        }
        None => 1,
    };
    // A reference picture may still be needed while the next is reconstructed.
    let slots = active + 1;
    check_limits(&caps, extent, slots, active, |limits| {
        if let Some(frame) = frame.as_ref() {
            (frame.report)(limits);
        }
    })?;
    // A single synthetic NAL checks framing and upload only. Never send this
    // incomplete picture to a decoder. Offset zero meets any valid alignment.
    if !(1..=packet::MAX_ALIGNMENT).contains(&caps.min_bitstream_buffer_offset_alignment) {
        return Err("unsupported decode offset alignment");
    }
    let sample: &[u8] = if avc {
        &[2, 0x65, 0x80]
    } else {
        &[3, 0x26, 1, 0x80]
    };
    let alignment = caps.min_bitstream_buffer_size_alignment;
    // Keep the exact Annex B bytes checked for this picture.
    let synthetic;
    let frame = match frame {
        Some(f) => {
            f.packet.align_for_device(alignment)?;
            Some(&*f)
        }
        None => None,
    };
    let packet = if let Some(f) = frame {
        &f.packet
    } else {
        synthetic = packet::Packet::from_mp4(codec, sample, 1, alignment)?;
        &synthetic
    };
    let header = caps.std_header_version;
    match parameters {
        Some(Parameters::Avc(pair))
            if pair.with_records(|sps, _| sps.level_idc) > avc_caps.max_level_idc =>
        {
            return Err("unsupported AVC level")
        }
        Some(Parameters::Hevc(triple))
            if triple.tier().general_level_idc > hevc_caps.max_level_idc =>
        {
            return Err("unsupported HEVC level")
        }
        _ => {}
    }

    use vk::{ImageUsageFlags as Usage, VideoDecodeCapabilityFlagsKHR as Mode};
    let dst = Usage::VIDEO_DECODE_DST_KHR | Usage::TRANSFER_SRC;
    let dpb = Usage::VIDEO_DECODE_DPB_KHR;
    let pictures = images::Plan {
        profile: &profile,
        format,
        extent,
        slots,
        references: dst | dpb,
        output: None,
    };
    let supports = |usage, layers| {
        let mut list =
            vk::VideoProfileListInfoKHR::default().profiles(core::slice::from_ref(&profile));
        let info = vk::PhysicalDeviceVideoFormatInfoKHR::default()
            .image_usage(usage)
            .push_next(&mut list);
        let query = queries.fp().get_physical_device_video_format_properties_khr;
        let mut count = 0;
        if query(card, &info, &mut count, ptr::null_mut()) != vk::Result::SUCCESS
            || !(1..=256).contains(&count)
        {
            return false;
        }
        let mut formats = vec![vk::VideoFormatPropertiesKHR::default(); count as usize];
        query(card, &info, &mut count, formats.as_mut_ptr()) == vk::Result::SUCCESS
            && formats.iter().take(count as usize).any(|p| {
                p.format == format
                    && p.image_type == vk::ImageType::TYPE_2D
                    && p.image_tiling == vk::ImageTiling::OPTIMAL
                    && p.image_usage_flags.contains(usage)
                    && [
                        p.component_mapping.r,
                        p.component_mapping.g,
                        p.component_mapping.b,
                        p.component_mapping.a,
                    ]
                    .iter()
                    .all(|&component| component == vk::ComponentSwizzle::IDENTITY)
            })
            && pictures.supports(instance, card, usage, layers)
    };
    let pictures =
        if common.flags.contains(Mode::DPB_AND_OUTPUT_COINCIDE) && supports(dst | dpb, slots) {
            pictures
        } else if common.flags.contains(Mode::DPB_AND_OUTPUT_DISTINCT)
            && supports(dpb, slots)
            && supports(dst, 1)
        {
            images::Plan {
                references: dpb,
                output: Some(dst),
                ..pictures
            }
        } else {
            return Err("no readable output and reference format");
        };
    let info = vk::VideoSessionCreateInfoKHR::default()
        .queue_family_index(family)
        .video_profile(&profile)
        .picture_format(format)
        .max_coded_extent(extent)
        .reference_picture_format(format)
        .max_dpb_slots(slots)
        .max_active_reference_pictures(active)
        .std_header_version(&header);
    session(
        instance, card, family, &names, &info, &pictures, packet, alignment, parameters, frame,
    )?;
    Ok(family)
}

unsafe fn session(
    instance: &ash::Instance,
    card: vk::PhysicalDevice,
    family: u32,
    names: &[&CStr],
    info: &vk::VideoSessionCreateInfoKHR<'_>,
    pictures: &images::Plan<'_>,
    packet: &packet::Packet,
    alignment: u64,
    parameters: Option<Parameters<'_>>,
    frame: Option<&decode::Frame<'_>>,
) -> Result<()> {
    let queues = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(family)
        .queue_priorities(&[1.0])];
    let names: Vec<_> = names.iter().map(|n| n.as_ptr()).collect();
    let create = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queues)
        .enabled_extension_names(&names);
    let mut sync = vk::PhysicalDeviceSynchronization2Features::default().synchronization2(true);
    let create = if frame.is_some() {
        create.push_next(&mut sync)
    } else {
        create
    };
    let device = instance
        .create_device(card, &create, None)
        .map_err(|_| "vkCreateDevice failed")?;
    let missing_update = parameters.is_some()
        && instance
            .get_device_proc_addr(
                device.handle(),
                c"vkUpdateVideoSessionParametersKHR".as_ptr(),
            )
            .is_none();
    let result = if (frame.is_some() && !decode::available(instance, &device))
        || missing_update
        || [
            c"vkCreateVideoSessionKHR",
            c"vkDestroyVideoSessionKHR",
            c"vkCreateVideoSessionParametersKHR",
            c"vkDestroyVideoSessionParametersKHR",
            c"vkGetVideoSessionMemoryRequirementsKHR",
            c"vkBindVideoSessionMemoryKHR",
            c"vkAllocateMemory",
            c"vkFreeMemory",
            c"vkCreateImage",
            c"vkGetImageMemoryRequirements",
            c"vkBindImageMemory",
            c"vkCreateImageView",
            c"vkDestroyImageView",
            c"vkDestroyImage",
            c"vkCreateBuffer",
            c"vkDestroyBuffer",
            c"vkGetBufferMemoryRequirements",
            c"vkBindBufferMemory",
            c"vkMapMemory",
            c"vkFlushMappedMemoryRanges",
            c"vkUnmapMemory",
        ]
        .iter()
        .any(|n| {
            instance
                .get_device_proc_addr(device.handle(), n.as_ptr())
                .is_none()
        }) {
        Err("missing video session command")
    } else {
        session::Session::open(
            instance,
            card,
            &device,
            info,
            pictures.profile.video_codec_operation,
        )
        .and_then(|session| {
            if let Some(records) = parameters {
                session.update(records)?;
            }
            let memory = instance.get_physical_device_memory_properties(card);
            let images = pictures.allocate(&device, &memory)?;
            let input = if let Some(clip) = frame.and_then(|f| f.clip.as_ref()) {
                input::Input::allocate(
                    &device,
                    &memory,
                    pictures.profile,
                    clip.capacity(alignment)?,
                )?
            } else {
                input::Input::upload(&device, &memory, pictures.profile, packet)?
            };
            if let Some(frame) = frame {
                let result = frame.execute(
                    instance, &device, family, &memory, &session, &images, pictures, &input,
                    alignment, packet,
                );
                if frame.pending.get() {
                    // A fence timeout does not cancel the driver's work.
                    core::mem::forget((input, images, session));
                }
                result
            } else {
                Ok(())
            }
        })
    };
    if !frame.is_some_and(|f| f.pending.get()) {
        device.destroy_device(None);
    }
    result
}
