// SPDX-License-Identifier: MIT
//! Explicit one-shot diagnostic on a selected Vulkan 1.3 adapter.
//! No fallback to a different device, software adapter or synthetic packet.
use super::{
    config::Config,
    readback::{buffer::Staging, Layout},
    Parameters, Profile, Result,
};
use ash::vk;
use core::cell::Cell;
mod record;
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

pub(super) struct Frame<'a> {
    pub sample: &'a [u8],
    pub length_size: usize,
    pub reference: &'a [u8],
    pub picture: vk::native::StdVideoDecodeH264PictureInfo,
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
    let config = Config::avcc(record)?;
    let idr = config.idr(sample, 1)?;
    let pair = idr.avc_parameters()?;
    let seq = idr.sequence;
    let layout = Layout::new(&seq)?;
    let pixels = seq.width as usize * seq.height as usize;
    let samples = pixels + pixels / 2;
    if reference.len() != samples {
        return Err("wrong AVC reference length");
    }
    let frame = Frame {
        sample,
        length_size: config.length_size,
        reference,
        picture: idr.avc_picture(&pair)?,
        layout,
        pending: Cell::new(false),
    };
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
                        if selected.replace((card, p.api_version)).is_some() {
                            return Err("ambiguous decoder adapter");
                        }
                    }
                }
                let (card, api) = selected.ok_or("no matching hardware adapter")?;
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
                    Profile::AvcHigh,
                    vk::Extent2D {
                        width: seq.coded_width,
                        height: seq.coded_height,
                    },
                    Some(Parameters::Avc(&pair)),
                    Some(&frame),
                )?;
                Ok(samples)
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
    picture: &'a vk::native::StdVideoDecodeH264PictureInfo,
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
        extent: vk::Extent2D,
        input: vk::Buffer,
        packet: &super::packet::Packet,
    ) -> Result<()> {
        let [(dpb, dpb_view), (output, output_view)] = images.handles()?;
        let parameters = session.parameters.ok_or("no parameters")?;
        let staging = Staging::new(device, memory, &self.layout)?;
        let mut h264 = vk::VideoDecodeH264ProfileInfoKHR::default()
            .std_profile_idc(100)
            .picture_layout(vk::VideoDecodeH264PictureLayoutFlagsKHR::PROGRESSIVE);
        let mut profile = vk::VideoProfileInfoKHR::default()
            .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_H264)
            .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
            .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
            .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
            .push_next(&mut h264);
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
        let query = match device.create_query_pool(
            &vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::RESULT_STATUS_ONLY_KHR)
                .query_count(1)
                .push_next(&mut profile),
            None,
        ) {
            Ok(q) => q,
            Err(_) => {
                device.destroy_command_pool(pool, None);
                return Err("decode status pool failed");
            }
        };
        let job = Job {
            query,
            session: session.handle,
            parameters,
            dpb,
            dpb_view,
            output,
            output_view,
            extent,
            input,
            range: packet.bytes.len() as u64,
            offsets: &packet.offsets,
            picture: &self.picture,
            staging: staging.buffer,
            layout: &self.layout,
        };
        let result = (|| {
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
            let fence = device
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .map_err(|_| "decode fence failed")?;
            let submit = vk::SubmitInfo::default().command_buffers(core::slice::from_ref(&cmd));
            if device.queue_submit(queue, &[submit], fence).is_err() {
                device.destroy_fence(fence, None);
                return Err("decode submission failed");
            }
            confirm_completion(&self.pending, |timeout| {
                device.wait_for_fences(&[fence], true, timeout)
            })?;
            device.destroy_fence(fence, None);
            let mut status = [vk::QueryResultStatusKHR::NOT_READY];
            device
                .get_query_pool_results(
                    query,
                    0,
                    &mut status,
                    vk::QueryResultFlags::WITH_STATUS_KHR,
                )
                .map_err(|_| "missing decode result")?;
            if status[0] != vk::QueryResultStatusKHR::COMPLETE {
                return Err("decoder rejected IDR");
            }
            staging.compare(&self.layout, self.reference)?;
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

// A failed wait does not imply cancellation. Keep all owners alive until
// the isolated process exits, including on an error other than TIMEOUT.
fn confirm_completion(
    pending: &Cell<bool>,
    wait: impl FnOnce(u64) -> core::result::Result<(), vk::Result>,
) -> Result<()> {
    pending.set(true);
    wait(2_000_000_000).map_err(|_| "decode completion unconfirmed, terminate probe")?;
    pending.set(false);
    Ok(())
}

#[test]
fn failed_fence_wait_keeps_resources_in_flight() {
    for result in [
        Ok(()),
        Err(vk::Result::TIMEOUT),
        Err(vk::Result::ERROR_DEVICE_LOST),
    ] {
        let pending = Cell::new(false);
        let done = confirm_completion(&pending, |timeout| {
            assert!(pending.get());
            assert_eq!(timeout, 2_000_000_000);
            result
        });
        assert_eq!(done.is_ok(), result.is_ok());
        assert_eq!(pending.get(), result.is_err());
    }
}
