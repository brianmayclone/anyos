// SPDX-License-Identifier: MIT
//! Explicit one-shot diagnostic on a selected Vulkan 1.3 adapter.
//! No fallback to a different device, software adapter or synthetic packet.
use super::{
    config::Config,
    readback::{buffer::Staging, Layout},
    Parameters, Profile, Result, VideoLimits,
};
use ash::vk;
use core::cell::Cell;
mod clip;
pub use clip::{
    verify_avc_clip, verify_hevc_clip, verify_hevc_clip_traced, verify_hevc_clip_with_limits,
};
#[cfg(target_os = "none")]
pub use clip::{verify_native_avc_clip, verify_native_hevc_clip};
mod comparison;
pub use comparison::{AvcComparison, HevcComparison};
mod queue;
pub use queue::{AvcQueue, HevcQueue};
mod record;
pub(crate) mod serial;
#[cfg(test)]
mod tests;

#[cfg(target_os = "none")]
/// # Safety
/// Same fixture and process lifetime requirements as [verify_avc].
pub unsafe fn verify_native_avc(
    vendor: u32,
    device: u32,
    record: &[u8],
    sample: &[u8],
    reference: &[u8],
) -> Result<usize> {
    verify_avc(&super::loader()?, vendor, device, record, sample, reference)
}

#[cfg(target_os = "none")]
/// # Safety
/// Same fixture and process lifetime requirements as [verify_idr].
pub unsafe fn verify_native_idr(
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    sample: &[u8],
    reference: &[u8],
) -> Result<Proof> {
    verify_idr(
        &super::loader()?,
        profile,
        vendor,
        device,
        record,
        sample,
        reference,
    )
}

pub struct Proof {
    pub name: alloc::string::String,
    pub vendor: u32,
    pub device: u32,
    pub samples: usize,
}

enum Picture {
    Avc(vk::native::StdVideoDecodeH264PictureInfo),
    Hevc(vk::native::StdVideoDecodeH265PictureInfo),
}

enum Target<'a> {
    Compare(&'a [u8]),
    Nv12(&'a Cell<Option<alloc::vec::Vec<u8>>>),
}

pub(super) struct Frame<'a> {
    pub report: fn(VideoLimits),
    pub clip: Option<clip::Clip<'a>>,
    pub packet: crate::packet::Packet,
    target: Target<'a>,
    picture: Picture,
    pub layout: Layout,
    pub pending: Cell<bool>,
}

/// Verify a single AVC IDR against the first planar reference frame.
///
/// # Safety
/// The caller must supply a valid, trusted bitstream matching its avcC.
/// Macroblock syntax is not validated. Keep the loader alive until exit.
/// This entry point is for an isolated diagnostic process with a trusted
/// generated IDR fixture. On an uncertain fence result, terminate the process
/// without reusing the device. No GPU-owned resource is freed on that path.
pub unsafe fn verify_avc(
    entry: &ash::Entry,
    vendor: u32,
    device: u32,
    record: &[u8],
    sample: &[u8],
    reference: &[u8],
) -> Result<usize> {
    verify_idr(
        entry,
        Profile::AvcHigh,
        vendor,
        device,
        record,
        sample,
        reference,
    )
    .map(|p| p.samples)
}

/// Compare one explicitly selected IDR against a tight planar 4:2:0 reference.
///
/// # Safety
/// Use only trusted generated fixtures matching the supplied avcC/hvcC.
/// Slice payloads are opaque. Keep the loader alive and exit the isolated
/// process after this call, including on an unconfirmed fence result.
pub unsafe fn verify_idr(
    entry: &ash::Entry,
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    sample: &[u8],
    reference: &[u8],
) -> Result<Proof> {
    verify_idr_with_limits(
        entry,
        profile,
        vendor,
        device,
        record,
        sample,
        reference,
        |_| {},
    )
}

/// Like [verify_idr], reporting the selected profile's limits after a
/// successful capabilities query, even if the requested picture cannot fit.
///
/// # Safety
/// The same fixture and process lifetime requirements as [verify_idr] apply.
pub unsafe fn verify_idr_with_limits(
    entry: &ash::Entry,
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    sample: &[u8],
    reference: &[u8],
    report: fn(VideoLimits),
) -> Result<Proof> {
    verify(
        entry, profile, vendor, device, record, sample, reference, None, report,
    )
}

unsafe fn verify(
    entry: &ash::Entry,
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    sample: &[u8],
    reference: &[u8],
    sequence: Option<(&[&[u8]], &[u8], clip::Trace)>,
    report: fn(VideoLimits),
) -> Result<Proof> {
    let config = match profile {
        Profile::AvcHigh => Config::avcc(record)?,
        _ => Config::hvcc(record)?,
    };
    if config.profile != profile {
        return Err("unexpected IDR profile");
    }
    let idr = config.idr(sample, 1)?;
    let (avc, hevc);
    let (parameters, picture) = match profile {
        Profile::AvcHigh => {
            avc = idr.avc_parameters()?;
            (Parameters::Avc(&avc), Picture::Avc(idr.avc_picture(&avc)?))
        }
        _ => {
            hevc = idr.hevc_parameters()?;
            (
                Parameters::Hevc(&hevc),
                Picture::Hevc(idr.hevc_picture(&hevc)?),
            )
        }
    };
    let seq = idr.sequence;
    let layout = Layout::new(&seq)?;
    let clip = match sequence {
        Some((units, order, trace)) => {
            let mut clip =
                clip::Clip::prepare(&config, parameters, units, order, &layout, reference)?;
            clip.trace = trace;
            Some(clip)
        }
        None => None,
    };
    verify_picture(
        entry,
        vendor,
        device,
        seq,
        parameters,
        Frame {
            report,
            clip,
            packet: idr.packet,
            target: Target::Compare(reference),
            picture,
            layout,
            pending: Cell::new(false),
        },
    )
}

/// Verify an isolated AVC High IDR from trusted DXVA short buffers.
/// # Safety
/// Supply trusted encoded macroblocks, a matching decoder description and
/// a live Vulkan loader. Exit after the comparison even on uncertain completion.
pub unsafe fn verify_dxva_avc(
    entry: &ash::Entry,
    vendor: u32,
    device: u32,
    parameters: &[u8],
    matrix: &[u8],
    bytes: &[u8],
    controls: &[u8],
    level_idc: u32,
    width: u32,
    height: u32,
    reference: &[u8],
    report: fn(VideoLimits),
) -> Result<Proof> {
    if parameters.get(4) != Some(&0) {
        return Err("diagnostic requires DXVA output surface zero");
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or("DXVA extent overflow")?;
    if pixels.checked_add(pixels / 2) != Some(reference.len()) {
        return Err("wrong IDR reference length");
    }
    let decoded = decode_dxva_avc(
        entry, vendor, device, parameters, matrix, bytes, controls, level_idc, width, height,
        report,
    )?;
    decoded.verify(reference)
}

/// Owned NV12 after successful fence, query and staging readback. The
/// destination layer in DXVA is independent of the private Vulkan DPB.
pub struct Nv12Frame {
    pub layer: u8,
    pub sequence: crate::sequence::Sequence,
    pub bytes: alloc::vec::Vec<u8>,
    proof: Proof,
}

impl Nv12Frame {
    fn verify(mut self, reference: &[u8]) -> Result<Proof> {
        self.proof.samples = Layout::new(&self.sequence)?
            .compare(&self.bytes, reference)
            .map_err(|_| "readback pixel mismatch")?;
        Ok(self.proof)
    }
}

/// Decode one AVC High reference IDR without requiring a reference image.
/// # Safety
/// Use only trusted DXVA short buffers and a live Vulkan loader in an
/// isolated process. Exit after the operation even on uncertain completion.
pub unsafe fn decode_dxva_avc(
    entry: &ash::Entry,
    vendor: u32,
    device: u32,
    parameters: &[u8],
    matrix: &[u8],
    bytes: &[u8],
    controls: &[u8],
    level_idc: u32,
    width: u32,
    height: u32,
    report: fn(VideoLimits),
) -> Result<Nv12Frame> {
    let idr = crate::sequence::DxvaAvcIdr::parse(
        parameters, matrix, bytes, controls, level_idc, width, height, 1,
    )?;
    let seq = idr.parameters.sequence;
    let output = Cell::new(None);
    let proof = verify_picture(
        entry,
        vendor,
        device,
        seq,
        Parameters::Avc(&idr.parameters),
        Frame {
            report,
            clip: None,
            packet: idr.packet,
            target: Target::Nv12(&output),
            picture: Picture::Avc(idr.picture),
            layout: Layout::new(&seq)?,
            pending: Cell::new(false),
        },
    )?;
    Ok(Nv12Frame {
        layer: parameters[4],
        sequence: seq,
        bytes: output.take().ok_or("missing NV12 readback")?,
        proof,
    })
}

unsafe fn verify_picture(
    entry: &ash::Entry,
    vendor: u32,
    device: u32,
    seq: crate::sequence::Sequence,
    parameters: Parameters<'_>,
    mut frame: Frame<'_>,
) -> Result<Proof> {
    let profile = seq.profile;
    let pixels = seq.width as usize * seq.height as usize;
    let samples = (pixels + pixels / 2)
        .checked_mul(frame.clip.as_ref().map_or(1, |c| c.order.len()))
        .ok_or("reference sample count overflow")?;
    if let Target::Compare(reference) = frame.target {
        if reference.len() != samples * if seq.bit_depth == 10 { 2 } else { 1 } {
            return Err("wrong IDR reference length");
        }
    }
    let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
    unsafe {
        let instance = entry
            .create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app),
                None,
            )
            .map_err(|_| "vkCreateInstance failed")?;
        let result = instance
            .enumerate_physical_devices()
            .map_err(|_| "enumeration failed")
            .and_then(|cards| {
                let mut selected = None;
                for card in cards {
                    let p = instance.get_physical_device_properties(card);
                    if p.vendor_id == vendor
                        && p.device_id == device
                        && matches!(
                            p.device_type,
                            vk::PhysicalDeviceType::DISCRETE_GPU
                                | vk::PhysicalDeviceType::INTEGRATED_GPU
                        )
                    {
                        if selected.replace((card, p)).is_some() {
                            return Err("ambiguous decoder adapter");
                        }
                    }
                }
                let (card, properties) = selected.ok_or("no matching hardware adapter")?;
                let api = properties.api_version;
                let name = properties
                    .device_name_as_c_str()
                    .map_err(|_| "invalid device name")?
                    .to_string_lossy()
                    .chars()
                    .map(|ch| {
                        if ch.is_control() || ch == '"' {
                            '_'
                        } else {
                            ch
                        }
                    })
                    .collect();
                if api < vk::API_VERSION_1_3
                    || entry
                        .get_instance_proc_addr(
                            instance.handle(),
                            c"vkGetPhysicalDeviceFeatures2".as_ptr(),
                        )
                        .is_none()
                {
                    return Err("Vulkan 1.3 required for decode");
                }
                let mut sync = vk::PhysicalDeviceSynchronization2Features::default();
                instance.get_physical_device_features2(
                    card,
                    &mut vk::PhysicalDeviceFeatures2::default().push_next(&mut sync),
                );
                if sync.synchronization2 != vk::TRUE {
                    return Err("synchronization2 unavailable");
                }
                super::check(
                    entry,
                    &instance,
                    card,
                    api,
                    profile,
                    vk::Extent2D {
                        width: seq.coded_width,
                        height: seq.coded_height,
                    },
                    Some(parameters),
                    Some(&mut frame),
                )?;
                Ok(Proof {
                    name,
                    vendor: properties.vendor_id,
                    device: properties.device_id,
                    samples: if matches!(frame.target, Target::Compare(_)) {
                        samples
                    } else {
                        0
                    },
                })
            });
        if !frame.pending.get() {
            instance.destroy_instance(None);
        }
        result
    }
}

pub(super) unsafe fn available(instance: &ash::Instance, device: &ash::Device) -> bool {
    [
        c"vkGetDeviceQueue",
        c"vkCreateCommandPool",
        c"vkDestroyCommandPool",
        c"vkAllocateCommandBuffers",
        c"vkBeginCommandBuffer",
        c"vkEndCommandBuffer",
        c"vkCmdPipelineBarrier2",
        c"vkCmdBeginVideoCodingKHR",
        c"vkCmdControlVideoCodingKHR",
        c"vkCmdDecodeVideoKHR",
        c"vkCmdEndVideoCodingKHR",
        c"vkCmdCopyImageToBuffer",
        c"vkCreateFence",
        c"vkDestroyFence",
        c"vkQueueSubmit",
        c"vkWaitForFences",
        c"vkCreateQueryPool",
        c"vkDestroyQueryPool",
        c"vkGetQueryPoolResults",
        c"vkCmdResetQueryPool",
        c"vkCmdBeginQuery",
        c"vkCmdEndQuery",
        c"vkInvalidateMappedMemoryRanges",
    ]
    .iter()
    .all(|n| {
        instance
            .get_device_proc_addr(device.handle(), n.as_ptr())
            .is_some()
    })
}

struct Job<'a> {
    query: vk::QueryPool,
    session: vk::VideoSessionKHR,
    parameters: vk::VideoSessionParametersKHR,
    dpb: vk::Image,
    dpb_view: vk::ImageView,
    output: vk::Image,
    output_view: vk::ImageView,
    extent: vk::Extent2D,
    input: vk::Buffer,
    range: u64,
    offsets: &'a [u32],
    picture: &'a Picture,
    staging: vk::Buffer,
    layout: &'a Layout,
}

impl Frame<'_> {
    pub(super) unsafe fn execute(
        &self,
        instance: &ash::Instance,
        device: &ash::Device,
        family: u32,
        memory: &vk::PhysicalDeviceMemoryProperties,
        session: &super::session::Session<'_>,
        images: &super::images::Pictures<'_>,
        plan: &super::images::Plan<'_>,
        input: &crate::input::Input<'_>,
        alignment: u64,
        packet: &super::packet::Packet,
    ) -> Result<()> {
        let [(dpb, dpb_view), (output, output_view)] = images.handles()?;
        let parameters = session.parameters.ok_or("no parameters")?;
        let staging = if self.clip.is_none() {
            Some(Staging::new(device, memory, &self.layout)?)
        } else {
            None
        };
        // Reuse the exact profile chain from session creation, including
        // codec-specific profile and both component depths. It remains live
        // through the synchronous query pool creation.
        let mut query_info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::RESULT_STATUS_ONLY_KHR)
            .query_count(1);
        query_info.p_next = core::ptr::from_ref(plan.profile).cast();
        let queue = device.get_device_queue(family, 0);
        if queue == vk::Queue::null() {
            return Err("missing decode queue");
        }
        let pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(family),
                None,
            )
            .map_err(|_| "decode command pool failed")?;
        let query = match device.create_query_pool(&query_info, None) {
            Ok(q) => q,
            Err(_) => {
                device.destroy_command_pool(pool, None);
                return Err("decode status pool failed");
            }
        };
        let result = (|| {
            if let Some(clip) = &self.clip {
                return clip.execute(
                    self,
                    instance,
                    device,
                    memory,
                    queue,
                    pool,
                    input,
                    alignment,
                    serial::VideoResources {
                        query,
                        session: session.handle,
                        parameters,
                        dpb,
                        dpb_view,
                        output,
                        output_view,
                        input: input.buffer,
                        staging: vk::Buffer::null(),
                        layers: plan.slots,
                    },
                );
            }
            let staging = staging.as_ref().ok_or("missing IDR staging")?;
            let job = Job {
                query,
                session: session.handle,
                parameters,
                dpb,
                dpb_view,
                output,
                output_view,
                extent: plan.extent,
                input: input.buffer,
                range: packet.bytes.len() as u64,
                offsets: &packet.offsets,
                picture: &self.picture,
                staging: staging.buffer,
                layout: &self.layout,
            };
            let cmd = device
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
                .map_err(|_| "decode command buffer failed")?[0];
            device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|_| "begin decode failed")?;
            record::record(device, instance, cmd, &job);
            device
                .end_command_buffer(cmd)
                .map_err(|_| "end decode failed")?;
            queue::submit_checked(
                device,
                queue,
                cmd,
                query,
                &self.pending,
                &mut None,
                "decoder rejected IDR",
            )?;
            match self.target {
                Target::Compare(reference) => {
                    staging.compare(&self.layout, reference)?;
                }
                Target::Nv12(output) => {
                    let mut data = alloc::vec::Vec::new();
                    data.try_reserve_exact(self.layout.len())
                        .map_err(|_| "NV12 allocation failed")?;
                    data.resize(self.layout.len(), 0);
                    staging.read(|planes| {
                        self.layout
                            .copy_nv12(planes, &mut data)
                            .map_err(|_| "invalid NV12 surface")
                    })?;
                    output.set(Some(data));
                }
            }
            Ok(())
        })();
        if self.pending.get() {
            core::mem::forget(staging);
        } else {
            device.destroy_query_pool(query, None);
            device.destroy_command_pool(pool, None);
        }
        result
    }
}

// Vulkan's Lost Device rules count DEVICE_LOST as submitted for resource
// lifetime. Only explicit rejection or a successful wait permits cleanup.
fn submit_and_wait(
    pending: &Cell<bool>,
    submitted: core::result::Result<(), vk::Result>,
    wait: impl FnOnce(u64) -> core::result::Result<(), vk::Result>,
    destroy_fence: impl FnOnce(),
) -> Result<()> {
    match submitted {
        Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY | vk::Result::ERROR_OUT_OF_HOST_MEMORY) => {
            destroy_fence();
            return Err("decode submission rejected");
        }
        Err(_) => {
            pending.set(true);
            return Err("decode submission unconfirmed, terminate probe");
        }
        Ok(()) => pending.set(true),
    }
    wait(2_000_000_000).map_err(|_| "decode completion unconfirmed, terminate probe")?;
    pending.set(false);
    destroy_fence();
    Ok(())
}

#[test]
fn submission_loss_keeps_fence_and_owners_while_rejection_releases_them() {
    for (error, retained) in [
        (vk::Result::ERROR_DEVICE_LOST, true),
        (vk::Result::ERROR_OUT_OF_DEVICE_MEMORY, false),
        (vk::Result::ERROR_OUT_OF_HOST_MEMORY, false),
    ] {
        let pending = Cell::new(false);
        let mut destroyed = false;
        let done = submit_and_wait(
            &pending,
            Err(error),
            |_| panic!("wait after failed submit"),
            || destroyed = true,
        );
        assert!(done.is_err());
        assert_eq!(pending.get(), retained);
        assert_eq!(destroyed, !retained);
    }
}

#[test]
fn failed_fence_wait_keeps_resources_in_flight() {
    for result in [
        Ok(()),
        Err(vk::Result::TIMEOUT),
        Err(vk::Result::ERROR_DEVICE_LOST),
    ] {
        let pending = Cell::new(false);
        let mut destroyed = false;
        let done = submit_and_wait(
            &pending,
            Ok(()),
            |timeout| {
                assert!(pending.get());
                assert_eq!(timeout, 2_000_000_000);
                result
            },
            || destroyed = true,
        );
        assert_eq!(done.is_ok(), result.is_ok());
        assert_eq!(pending.get(), result.is_err());
        assert_eq!(destroyed, result.is_ok());
    }
}
