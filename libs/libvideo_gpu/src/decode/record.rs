// SPDX-License-Identifier: MIT
//! One progressive AVC or HEVC IDR and a two-plane readback on the same queue.
use super::{Job, Picture};
use ash::{khr, vk};
use vk::{AccessFlags2 as Access, ImageLayout, PipelineStageFlags2 as Stage};

pub(super) fn image_barrier(image: vk::Image) -> vk::ImageMemoryBarrier2<'static> {
    // COLOR transitions both planes of a non-disjoint image together.
    vk::ImageMemoryBarrier2::default()
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1),
        )
}

pub(super) fn buffer_barrier(buffer: vk::Buffer, size: u64) -> vk::BufferMemoryBarrier2<'static> {
    vk::BufferMemoryBarrier2::default()
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .buffer(buffer)
        .size(size)
}

/// # Safety
/// The caller supplies a recording command buffer for a decode and transfer
/// queue with synchronization2, fresh images, a flushed input and a matching
/// session, parameters and IDR. Resources must stay live through completion.
pub(super) unsafe fn record(
    device: &ash::Device,
    instance: &ash::Instance,
    cmd: vk::CommandBuffer,
    job: &Job<'_>,
) {
    let video = khr::video_queue::Device::new(instance, device);
    let decode = khr::video_decode_queue::Device::new(instance, device);
    let shared = job.output == job.dpb;
    let dpb_layout = ImageLayout::VIDEO_DECODE_DPB_KHR;
    let output_layout = if shared {
        dpb_layout
    } else {
        ImageLayout::VIDEO_DECODE_DST_KHR
    };

    // Coincident output is the DPB picture itself. Transition it only once.
    let prepare = |image, layout| {
        image_barrier(image)
            .old_layout(ImageLayout::UNDEFINED)
            .new_layout(layout)
            .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
            .dst_access_mask(Access::VIDEO_DECODE_WRITE_KHR)
    };
    let images = [
        prepare(job.dpb, dpb_layout),
        prepare(job.output, output_layout),
    ];
    let input = [buffer_barrier(job.input, job.range)
        .src_stage_mask(Stage::HOST)
        .src_access_mask(Access::HOST_WRITE)
        .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
        .dst_access_mask(Access::VIDEO_DECODE_READ_KHR)];
    device.cmd_pipeline_barrier2(
        cmd,
        &vk::DependencyInfo::default()
            .buffer_memory_barriers(&input)
            .image_memory_barriers(&images[..if shared { 1 } else { 2 }]),
    );

    let resource = |view| {
        vk::VideoPictureResourceInfoKHR::default()
            .coded_extent(job.extent)
            .image_view_binding(view)
    };
    let dpb = resource(job.dpb_view);
    // Bind the resource with no previous association. Reset initializes
    // the session, then the IDR installs its reconstructed frame in slot 0.
    let slots = [vk::VideoReferenceSlotInfoKHR::default()
        .slot_index(-1)
        .picture_resource(&dpb)];
    let begin = vk::VideoBeginCodingInfoKHR::default()
        .video_session(job.session)
        .video_session_parameters(job.parameters)
        .reference_slots(&slots);
    device.cmd_reset_query_pool(cmd, job.query, 0, 1);
    (video.fp().cmd_begin_video_coding_khr)(cmd, &begin);
    let reset =
        vk::VideoCodingControlInfoKHR::default().flags(vk::VideoCodingControlFlagsKHR::RESET);
    (video.fp().cmd_control_video_coding_khr)(cmd, &reset);

    let setup = vk::VideoReferenceSlotInfoKHR::default()
        .slot_index(0)
        .picture_resource(&dpb);
    let info = vk::VideoDecodeInfoKHR::default()
        .src_buffer(job.input)
        .src_buffer_range(job.range)
        .dst_picture_resource(resource(job.output_view));
    device.cmd_begin_query(cmd, job.query, 0, vk::QueryControlFlags::empty());
    match job.picture {
        Picture::Avc(pic) => {
            // Both field flags clear denote a complete progressive frame.
            let reference = crate::sequence::avc_reference(pic);
            let mut slot =
                vk::VideoDecodeH264DpbSlotInfoKHR::default().std_reference_info(&reference);
            let setup = setup.push_next(&mut slot);
            let mut picture = vk::VideoDecodeH264PictureInfoKHR::default()
                .std_picture_info(pic)
                .slice_offsets(job.offsets);
            let info = info.setup_reference_slot(&setup).push_next(&mut picture);
            (decode.fp().cmd_decode_video_khr)(cmd, &info);
        }
        Picture::Hevc(pic) => {
            let reference = crate::sequence::hevc_reference(pic.PicOrderCntVal, false);
            let mut slot =
                vk::VideoDecodeH265DpbSlotInfoKHR::default().std_reference_info(&reference);
            let setup = setup.push_next(&mut slot);
            let mut picture = vk::VideoDecodeH265PictureInfoKHR::default()
                .std_picture_info(pic)
                .slice_segment_offsets(job.offsets);
            let info = info.setup_reference_slot(&setup).push_next(&mut picture);
            (decode.fp().cmd_decode_video_khr)(cmd, &info);
        }
    }
    device.cmd_end_query(cmd, job.query, 0);
    (video.fp().cmd_end_video_coding_khr)(cmd, &vk::VideoEndCodingInfoKHR::default());

    copy_output(
        device,
        cmd,
        job.output,
        output_layout,
        job.staging,
        job.layout,
        None,
    );
}

pub(super) unsafe fn copy_output(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    output_layout: ImageLayout,
    staging: vk::Buffer,
    layout: &super::Layout,
    restore_layer: Option<u32>,
) {
    let copy_layout = ImageLayout::TRANSFER_SRC_OPTIMAL;
    let layer = restore_layer.unwrap_or(0);
    let mut barrier = image_barrier(image);
    barrier.subresource_range.base_array_layer = layer;
    let output = [barrier
        .old_layout(output_layout)
        .new_layout(copy_layout)
        .src_stage_mask(Stage::VIDEO_DECODE_KHR)
        .src_access_mask(Access::VIDEO_DECODE_WRITE_KHR)
        .dst_stage_mask(Stage::COPY)
        .dst_access_mask(Access::TRANSFER_READ)];
    device.cmd_pipeline_barrier2(
        cmd,
        &vk::DependencyInfo::default().image_memory_barriers(&output),
    );
    device.cmd_copy_image_to_buffer(cmd, image, copy_layout, staging, &layout.regions(layer));
    // Only the reconstructed layer left the DPB layout. Restore it before
    // the next coding scope may bind it as a reference or overwrite it.
    if restore_layer.is_some() {
        let restore = [barrier
            .old_layout(copy_layout)
            .new_layout(output_layout)
            .src_stage_mask(Stage::COPY)
            .src_access_mask(Access::TRANSFER_READ)
            .dst_stage_mask(Stage::VIDEO_DECODE_KHR)
            .dst_access_mask(Access::VIDEO_DECODE_READ_KHR | Access::VIDEO_DECODE_WRITE_KHR)];
        device.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&restore),
        );
    }

    let host = [buffer_barrier(staging, layout.len() as u64)
        .src_stage_mask(Stage::COPY)
        .src_access_mask(Access::TRANSFER_WRITE)
        .dst_stage_mask(Stage::HOST)
        .dst_access_mask(Access::HOST_READ)];
    device.cmd_pipeline_barrier2(
        cmd,
        &vk::DependencyInfo::default().buffer_memory_barriers(&host),
    );
}
