// SPDX-License-Identifier: MIT
//! Serial HEVC recording. One completed decode and readback per command buffer.
use super::{
    record::{buffer_barrier, copy_output, image_barrier},
    Layout, Result,
};
use crate::sequence::HevcReferences;
use ash::{khr, vk};
use vk::{AccessFlags2 as Access, ImageLayout, PipelineStageFlags2 as Stage};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HevcResources {
    pub query: vk::QueryPool,
    pub session: vk::VideoSessionKHR,
    pub parameters: vk::VideoSessionParametersKHR,
    pub dpb: vk::Image,
    pub dpb_view: vk::ImageView,
    pub output: vk::Image,
    pub output_view: vk::ImageView,
    pub input: vk::Buffer,
    pub staging: vk::Buffer,
    pub layers: u32,
}

#[derive(Default)]
pub struct HevcRecorder {
    resources: Option<HevcResources>,
    slots: [Option<i32>; 16],
}

impl HevcRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build the barriers and coding scope without calling any driver.
    /// On callback success advance the speculative state. Discard this
    /// recorder on any subsequent failure to submit or complete the frame.
    pub fn with_frame(
        &mut self,
        r: &HevcResources,
        plan: &HevcReferences,
        layout: &Layout,
        emit: impl FnOnce(
            bool,
            &[vk::ImageMemoryBarrier2<'_>],
            &vk::BufferMemoryBarrier2<'_>,
            &vk::VideoBeginCodingInfoKHR<'_>,
            &vk::VideoDecodeInfoKHR<'_>,
        ) -> Result<()>,
    ) -> Result<()> {
        let first = self.resources.is_none();
        plan.check_layout(layout, first)?;
        if self.resources.is_some_and(|prior| prior != *r)
            || r.query == vk::QueryPool::null()
            || r.dpb == vk::Image::null()
            || r.output == vk::Image::null()
            || (r.output == r.dpb) != (r.output_view == r.dpb_view)
            || r.staging == vk::Buffer::null()
            || r.staging == r.input
            || !(1..=16).contains(&r.layers)
        {
            return Err("invalid or changed HEVC recording resources");
        }
        for (i, old) in self.slots.iter().enumerate() {
            // Following pictures may be retained without being read today.
            // Never install a reference solely because a later plan names it.
            if let Some(poc) = plan.retained[i] {
                let setup = plan.setup == Some(i as u8);
                if i >= r.layers as usize
                    || (if setup {
                        plan.poc != poc
                    } else {
                        *old != Some(poc)
                    })
                {
                    return Err("HEVC retained reference was not recorded");
                }
            }
            if let Some(poc) = plan.reference_poc(i as u8) {
                if *old != Some(poc) {
                    return Err("HEVC active reference was not recorded");
                }
            }
        }
        let dpb_layout = ImageLayout::VIDEO_DECODE_DPB_KHR;
        let mut dpb = image_barrier(r.dpb)
            .new_layout(dpb_layout)
            .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
            .dst_access_mask(Access::VIDEO_DECODE_READ_KHR | Access::VIDEO_DECODE_WRITE_KHR);
        dpb.subresource_range.layer_count = r.layers;
        let mut dst = image_barrier(r.output)
            .new_layout(ImageLayout::VIDEO_DECODE_DST_KHR)
            .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
            .dst_access_mask(Access::VIDEO_DECODE_WRITE_KHR);
        if !first {
            dpb = dpb
                .old_layout(dpb_layout)
                .src_stage_mask(Stage::VIDEO_DECODE_KHR)
                .src_access_mask(Access::VIDEO_DECODE_WRITE_KHR);
            dst = dst
                .old_layout(ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_stage_mask(Stage::COPY)
                .src_access_mask(Access::TRANSFER_READ);
        }
        plan.with_coding_scope(
            r.session,
            r.parameters,
            r.input,
            r.output_view,
            r.dpb_view,
            r.layers,
            |begin, info| {
                let input = buffer_barrier(r.input, info.src_buffer_range)
                    .src_stage_mask(Stage::HOST)
                    .src_access_mask(Access::HOST_WRITE)
                    .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
                    .dst_access_mask(Access::VIDEO_DECODE_READ_KHR);
                let images = [dpb, dst];
                let count = if r.output == r.dpb { 1 } else { 2 };
                emit(first, &images[..count], &input, begin, info)
            },
        )??;
        self.slots = plan.retained;
        self.resources = Some(*r);
        Ok(())
    }

    /// Record only. The caller owns submission, timeout and query checks.
    ///
    /// # Safety
    /// Supply matching live resources on one synchronization2 decode/transfer
    /// queue, a recording command buffer, a flushed planned packet,
    /// fresh images on first use and sufficiently sized input and staging.
    /// Keep resources live through completion. Before reusing them require
    /// fence completion, successful decode status and consumption of the copy.
    /// Discard this recorder if any of those steps fails.
    pub unsafe fn record(
        &mut self,
        device: &ash::Device,
        instance: &ash::Instance,
        cmd: vk::CommandBuffer,
        r: &HevcResources,
        plan: &HevcReferences,
        layout: &Layout,
    ) -> Result<()> {
        if cmd == vk::CommandBuffer::null() {
            return Err("missing HEVC command buffer");
        }
        self.with_frame(r, plan, layout, |first, images, input, begin, info| {
            let video = khr::video_queue::Device::new(instance, device);
            let decode = khr::video_decode_queue::Device::new(instance, device);
            let barriers = vk::DependencyInfo::default()
                .buffer_memory_barriers(core::slice::from_ref(input))
                .image_memory_barriers(images);
            device.cmd_pipeline_barrier2(cmd, &barriers);
            device.cmd_reset_query_pool(cmd, r.query, 0, 1);
            (video.fp().cmd_begin_video_coding_khr)(cmd, begin);
            if first {
                let reset = vk::VideoCodingControlInfoKHR::default()
                    .flags(vk::VideoCodingControlFlagsKHR::RESET);
                (video.fp().cmd_control_video_coding_khr)(cmd, &reset);
            }
            device.cmd_begin_query(cmd, r.query, 0, vk::QueryControlFlags::empty());
            (decode.fp().cmd_decode_video_khr)(cmd, info);
            device.cmd_end_query(cmd, r.query, 0);
            (video.fp().cmd_end_video_coding_khr)(cmd, &vk::VideoEndCodingInfoKHR::default());
            copy_output(
                device,
                cmd,
                r.output,
                if r.output == r.dpb {
                    ImageLayout::VIDEO_DECODE_DPB_KHR
                } else {
                    ImageLayout::VIDEO_DECODE_DST_KHR
                },
                r.staging,
                layout,
                if r.output == r.dpb {
                    Some(info.dst_picture_resource.base_array_layer)
                } else {
                    None
                },
            );
            Ok(())
        })
    }
}
