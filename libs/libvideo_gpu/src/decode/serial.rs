// SPDX-License-Identifier: MIT
//! Serial AVC and HEVC recording. One completed decode and readback per command buffer.
use super::{
    record::{buffer_barrier, copy_output, image_barrier},
    Layout, Result,
};
use crate::sequence::{AvcFrame, HevcReferences, Sequence};
use ash::{khr, vk};
use vk::{AccessFlags2 as Access, ImageLayout, PipelineStageFlags2 as Stage};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VideoResources {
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

pub type HevcResources = VideoResources;
pub type HevcRecorder = Recorder<HevcReferences>;
pub type AvcRecorder = Recorder<AvcFrame>;

// The plan fixes the codec and history type for the lifetime of a recorder.
pub trait Plan {
    const STOPPED: &'static str;
    const REJECTED: &'static str;
    type History: Default;
    fn advance(
        &self,
        history: &Self::History,
        layout: &Layout,
        r: &VideoResources,
        first: bool,
    ) -> Result<Self::History>;
    fn scope<T>(
        &self,
        r: &VideoResources,
        record: impl FnOnce(&vk::VideoBeginCodingInfoKHR<'_>, &vk::VideoDecodeInfoKHR<'_>) -> T,
    ) -> Result<T>;
}

impl Plan for HevcReferences {
    const STOPPED: &'static str = "HEVC sequence stopped";
    const REJECTED: &'static str = "decoder rejected HEVC picture";
    type History = [Option<i32>; 16];
    fn advance(
        &self,
        history: &Self::History,
        layout: &Layout,
        r: &VideoResources,
        first: bool,
    ) -> Result<Self::History> {
        self.check_layout(layout, first)?;
        for (i, old) in history.iter().enumerate() {
            // Following pictures may be retained without being read today.
            // Never install a reference solely because a later plan names it.
            if let Some(poc) = self.retained[i] {
                let setup = self.setup == Some(i as u8);
                if i >= r.layers as usize
                    || (if setup {
                        self.poc != poc
                    } else {
                        *old != Some(poc)
                    })
                {
                    return Err("HEVC retained reference was not recorded");
                }
            }
            if let Some(poc) = self.reference_poc(i as u8) {
                if *old != Some(poc) {
                    return Err("HEVC active reference was not recorded");
                }
            }
        }
        Ok(self.retained)
    }
    fn scope<T>(
        &self,
        r: &VideoResources,
        record: impl FnOnce(&vk::VideoBeginCodingInfoKHR<'_>, &vk::VideoDecodeInfoKHR<'_>) -> T,
    ) -> Result<T> {
        self.with_coding_scope(
            r.session,
            r.parameters,
            r.input,
            r.output_view,
            r.dpb_view,
            r.layers,
            record,
        )
    }
}

#[derive(Default)]
pub struct AvcHistory {
    previous: Option<(u8, u16, i32)>,
    parameters: Option<(Sequence, u8, u32)>,
}

impl Plan for AvcFrame {
    const STOPPED: &'static str = "AVC sequence stopped";
    const REJECTED: &'static str = "decoder rejected AVC picture";
    type History = AvcHistory;
    fn advance(
        &self,
        history: &AvcHistory,
        layout: &Layout,
        _: &VideoResources,
        first: bool,
    ) -> Result<AvcHistory> {
        let pic = &self.picture;
        let params = (self.sequence, pic.pic_parameter_set_id, self.modulus);
        if layout.seq != self.sequence
            || self.sequence.id != u32::from(pic.seq_parameter_set_id)
            || history.parameters.is_some_and(|p| p != params)
        {
            return Err("AVC recording parameters changed");
        }
        let (number, poc) = match (&self.previous, history.previous) {
            (None, None) if first => (0, 0),
            (Some((slot, previous)), Some((old_slot, old_num, old_poc)))
                if !first
                    && *slot == old_slot
                    && previous.FrameNum == old_num
                    && previous.PicOrderCnt == [old_poc; 2] =>
            {
                (
                    ((u32::from(old_num) + 1) % self.modulus) as u16,
                    old_poc.checked_add(2).ok_or("AVC recording POC overflow")?,
                )
            }
            _ => return Err("AVC reference was not recorded"),
        };
        if pic.frame_num != number || pic.PicOrderCnt != [poc; 2] {
            return Err("unexpected AVC recording order");
        }
        Ok(AvcHistory {
            previous: Some((self.setup, number, poc)),
            parameters: Some(params),
        })
    }
    fn scope<T>(
        &self,
        r: &VideoResources,
        record: impl FnOnce(&vk::VideoBeginCodingInfoKHR<'_>, &vk::VideoDecodeInfoKHR<'_>) -> T,
    ) -> Result<T> {
        self.with_coding_scope(
            r.session,
            r.parameters,
            r.input,
            r.output_view,
            r.dpb_view,
            r.layers,
            record,
        )
    }
}

pub struct Recorder<P: Plan> {
    resources: Option<VideoResources>,
    history: P::History,
}

impl<P: Plan> Default for Recorder<P> {
    fn default() -> Self {
        Self {
            resources: None,
            history: Default::default(),
        }
    }
}

impl<P: Plan> Recorder<P> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build the barriers and coding scope without calling any driver.
    /// On callback success advance the speculative state. Discard this
    /// recorder on any subsequent failure to submit or complete the frame.
    pub fn with_frame(
        &mut self,
        r: &VideoResources,
        plan: &P,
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
        if self.resources.is_some_and(|prior| prior != *r)
            || r.query == vk::QueryPool::null()
            || r.dpb == vk::Image::null()
            || r.output == vk::Image::null()
            || (r.output == r.dpb) != (r.output_view == r.dpb_view)
            || r.staging == vk::Buffer::null()
            || r.staging == r.input
            || !(1..=16).contains(&r.layers)
        {
            return Err("invalid or changed video recording resources");
        }
        let next = plan.advance(&self.history, layout, r, first)?;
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
        plan.scope(r, |begin, info| {
            let input = buffer_barrier(r.input, info.src_buffer_range)
                .src_stage_mask(Stage::HOST)
                .src_access_mask(Access::HOST_WRITE)
                .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
                .dst_access_mask(Access::VIDEO_DECODE_READ_KHR);
            let images = [dpb, dst];
            let count = if r.output == r.dpb { 1 } else { 2 };
            emit(first, &images[..count], &input, begin, info)
        })??;
        self.history = next;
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
        r: &VideoResources,
        plan: &P,
        layout: &Layout,
    ) -> Result<()> {
        if cmd == vk::CommandBuffer::null() {
            return Err("missing video command buffer");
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
