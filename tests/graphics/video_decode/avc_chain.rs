// SPDX-License-Identifier: MIT
//! Cross-check the generated progressive AVC chain, including frame_num wrap.
use crate::queue::{self, AvcModel};
use anyos_std::{fs, println};
use libvideo_gpu::{
    config::Config,
    readback::Layout,
    sequence::{AvcChain, AvcFrame},
    vk::{self, Handle},
    AvcComparison, AvcRecorder, VideoResources,
};

type Result<T> = core::result::Result<T, &'static str>;

fn take<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let [a, b, c, d, rest @ ..] = *input else {
        return Err("short AVC sample header");
    };
    let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
    let (sample, tail) = rest.split_at_checked(len).ok_or("short AVC sample")?;
    *input = tail;
    Ok(sample)
}

pub fn check() -> Result<()> {
    let cfg = fs::read_to_vec("/System/bin/avcp.cfg").map_err(|_| "missing avcp.cfg")?;
    let data = fs::read_to_vec("/System/bin/avcp.gop").map_err(|_| "missing avcp.gop")?;
    let config = Config::avcc(&cfg)?;
    let mut input = data.as_slice();
    let (mut chain, first) = AvcChain::start(&config, take(&mut input)?, 96)?;
    if first.previous.is_some() || first.setup != 0 || first.picture.flags.IdrPicFlag() != 1 {
        return Err("unexpected AVC IDR");
    }
    let layout = Layout::new(&config.sequence(0)?)?;
    let planar = fs::read_to_vec("/System/bin/avcp.planar").map_err(|_| "missing avcp.planar")?;
    let planes = fs::read_to_vec("/System/bin/avcp.planes").map_err(|_| "missing avcp.planes")?;
    const BYTES: usize = 128 * 96 * 3 / 2;
    if planes.len() != 19 * BYTES {
        return Err("wrong NV12 clip size");
    }
    // ffprobe checked that display and packet order agree for this P-only chain.
    let order: [u8; 19] = core::array::from_fn(|i| i as u8);
    let (device, memory) = queue::comparison_device();
    let make = || unsafe { AvcComparison::new(&device, &memory, &layout, &order, &planar) };
    let mut staged = [make()?, make()?, make()?];
    let mut recorders = [AvcRecorder::new(), AvcRecorder::new()];
    let mut queues = [AvcModel::new(), AvcModel::new()];
    check_scopes(
        &mut recorders,
        &mut queues,
        &mut staged,
        &planes[..BYTES],
        &layout,
        &first,
        0,
    )?;
    let mut wraps = 0;
    for i in 1..19u16 {
        let sample = take(&mut input)?;
        if i == 15 {
            // A skipped frame before wrap must not replace the reference.
            let mut ahead = input;
            if chain.push(take(&mut ahead)?, 96).is_ok() {
                return Err("accepted AVC frame gap");
            }
        }
        let frame = chain.push(sample, 96)?;
        check_scopes(
            &mut recorders,
            &mut queues,
            &mut staged,
            &planes[usize::from(i) * BYTES..][..BYTES],
            &layout,
            &frame,
            i,
        )?;
        let pic = frame.picture;
        let (slot, reference) = frame.previous.ok_or("missing AVC reference")?;
        if pic.frame_num != i % 16
            || pic.PicOrderCnt != [2 * i32::from(i); 2]
            || pic.flags.is_reference() != 1
            || pic.flags.is_intra() != 0
            || pic.flags.IdrPicFlag() != 0
            || frame.setup != (i % 2) as u8
            || slot == frame.setup
            || reference.FrameNum != (i - 1) % 16
            || reference.PicOrderCnt != [2 * i32::from(i - 1); 2]
            || frame.packet.bytes.len() % 96 != 0
        {
            return Err("wrong AVC prediction or picture order");
        }
        wraps += usize::from(pic.frame_num == 0);
    }
    if !input.is_empty() || wraps != 1 {
        return Err("wrong AVC sequence length or wrap count");
    }
    let [shared, distinct, omitted] = staged;
    if shared.finish()? != 19 || distinct.finish()? != 19 || omitted.finish().is_ok() {
        return Err("wrong AVC comparison result");
    }
    println!("VIDEO AVC staging frames=19 modes=2 omitted=rejected decoded=0");
    println!("VIDEO AVC queue frames=19 modes=2 decoded=0");
    println!("VIDEO AVC chain frames=19 wraps={} decoded=0", wraps);
    Ok(())
}

const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 128,
    height: 96,
};

// The caller checks these temporary chains inside with_frame only.
unsafe fn check_slot(
    slot: &vk::VideoReferenceSlotInfoKHR,
    i: u16,
    dpb: vk::ImageView,
) -> Result<()> {
    let resource = slot
        .p_picture_resource
        .as_ref()
        .ok_or("missing AVC DPB resource")?;
    if slot.slot_index != i32::from(i % 2)
        || resource.base_array_layer != u32::from(i % 2)
        || resource.image_view_binding != dpb
        || resource.coded_extent != EXTENT
        || slot.p_next.is_null()
        || (*slot.p_next.cast::<vk::BaseInStructure>()).s_type
            != vk::StructureType::VIDEO_DECODE_H264_DPB_SLOT_INFO_KHR
    {
        return Err("wrong AVC DPB binding");
    }
    let codec = &*slot.p_next.cast::<vk::VideoDecodeH264DpbSlotInfoKHR>();
    let reference = codec
        .p_std_reference_info
        .as_ref()
        .ok_or("missing AVC slot picture")?;
    if reference.FrameNum != i % 16 || reference.PicOrderCnt != [2 * i32::from(i); 2] {
        return Err("wrong AVC DPB frame number or POC");
    }
    Ok(())
}

fn check_barriers(
    r: &VideoResources,
    first: bool,
    images: &[vk::ImageMemoryBarrier2],
    input: &vk::BufferMemoryBarrier2,
    size: u64,
) -> Result<()> {
    use vk::{AccessFlags2 as Access, ImageLayout as Image, PipelineStageFlags2 as Stage};
    if input.buffer != r.input
        || input.offset != 0
        || input.size != size
        || input.src_stage_mask != Stage::HOST
        || input.src_access_mask != Access::HOST_WRITE
        || input.dst_stage_mask != Stage::VIDEO_DECODE_KHR
        || input.dst_access_mask != Access::VIDEO_DECODE_READ_KHR
        || images.len() != 1 + usize::from(r.dpb != r.output)
    {
        return Err("wrong AVC input barrier or image count");
    }
    for (n, b) in images.iter().enumerate() {
        let dpb = n == 0;
        let (image, new, layers, access) = if dpb {
            (
                r.dpb,
                Image::VIDEO_DECODE_DPB_KHR,
                r.layers,
                Access::VIDEO_DECODE_READ_KHR | Access::VIDEO_DECODE_WRITE_KHR,
            )
        } else {
            (
                r.output,
                Image::VIDEO_DECODE_DST_KHR,
                1,
                Access::VIDEO_DECODE_WRITE_KHR,
            )
        };
        let (old, stage, source) = if first {
            (Image::UNDEFINED, Stage::NONE, Access::NONE)
        } else if dpb {
            (
                Image::VIDEO_DECODE_DPB_KHR,
                Stage::VIDEO_DECODE_KHR,
                Access::VIDEO_DECODE_WRITE_KHR,
            )
        } else {
            (
                Image::TRANSFER_SRC_OPTIMAL,
                Stage::COPY,
                Access::TRANSFER_READ,
            )
        };
        if b.image != image
            || b.old_layout != old
            || b.new_layout != new
            || b.src_stage_mask != stage
            || b.src_access_mask != source
            || b.dst_stage_mask != Stage::VIDEO_DECODE_KHR
            || b.dst_access_mask != access
            || b.subresource_range.aspect_mask != vk::ImageAspectFlags::COLOR
            || b.subresource_range.base_array_layer != 0
            || b.subresource_range.layer_count != layers
        {
            return Err("wrong AVC image barrier");
        }
    }
    Ok(())
}

fn check_scopes(
    recorders: &mut [AvcRecorder; 2],
    queues: &mut [AvcModel; 2],
    staged: &mut [AvcComparison<'_, '_>; 3],
    planes: &[u8],
    layout: &Layout,
    frame: &AvcFrame,
    i: u16,
) -> Result<()> {
    let session = vk::VideoSessionKHR::from_raw(1);
    let params = vk::VideoSessionParametersKHR::from_raw(2);
    let input = vk::Buffer::from_raw(3);
    let dpb = vk::ImageView::from_raw(4);
    let active = u32::from(i != 0);
    for ((recorder, queue), output) in recorders
        .iter_mut()
        .zip(queues)
        .zip([dpb, vk::ImageView::from_raw(5)])
    {
        let layer = if output == dpb { u32::from(i % 2) } else { 0 };
        let resources = VideoResources {
            query: vk::QueryPool::from_raw(6),
            session,
            parameters: params,
            dpb: vk::Image::from_raw(7),
            dpb_view: dpb,
            output: vk::Image::from_raw(if output == dpb { 7 } else { 8 }),
            output_view: output,
            input,
            staging: vk::Buffer::from_raw(9),
            layers: 2,
        };
        if i == 16 {
            // A wrapped frame_num of zero must never start a fresh recorder.
            if AvcRecorder::new().with_frame(&resources, frame, layout, |_, _, _, _, _| Ok(()))
                != Err("AVC reference was not recorded")
            {
                return Err("accepted wrapped AVC P frame without a reference");
            }
            // Reject the first callback at frame_num wrap. The retry below
            // must still find frame 15 as the preceding reference.
            let mut called = false;
            let failed = recorder.with_frame(&resources, frame, layout, |_, _, _, _, _| {
                called = true;
                Err("deliberate AVC callback failure")
            });
            if !called || failed != Err("deliberate AVC callback failure") {
                return Err("AVC callback failure lost");
            }
        }
        recorder.with_frame(
            &resources,
            frame,
            layout,
            |initial, images, barrier, begin, decode| {
                if initial != (i == 0) {
                    return Err("unexpected AVC reset");
                }
                check_barriers(
                    &resources,
                    initial,
                    images,
                    barrier,
                    frame.packet.bytes.len() as u64,
                )?;
                let dst = &decode.dst_picture_resource;
                if begin.video_session != session
                    || begin.video_session_parameters != params
                    || begin.reference_slot_count != 1 + active
                    || begin.p_reference_slots.is_null()
                    || decode.reference_slot_count != active
                    || decode.src_buffer != input
                    || decode.src_buffer_offset != 0
                    || decode.src_buffer_range != frame.packet.bytes.len() as u64
                    || dst.image_view_binding != output
                    || dst.base_array_layer != layer
                    || dst.coded_extent != EXTENT
                {
                    return Err("wrong AVC coding scope");
                }
                // Nested descriptors remain live until this callback returns.
                unsafe {
                    let setup = decode
                        .p_setup_reference_slot
                        .as_ref()
                        .ok_or("missing AVC setup slot")?;
                    check_slot(setup, i, dpb)?;
                    let first = &*begin.p_reference_slots;
                    if first.slot_index != -1
                        || !first.p_next.is_null()
                        || first.p_picture_resource != setup.p_picture_resource
                    {
                        return Err("wrong AVC reconstruction binding");
                    }
                    if i != 0 {
                        let bound = &*begin.p_reference_slots.add(1);
                        let used = decode
                            .p_reference_slots
                            .as_ref()
                            .ok_or("missing AVC previous slot")?;
                        check_slot(bound, i - 1, dpb)?;
                        check_slot(used, i - 1, dpb)?;
                        if bound.p_picture_resource != used.p_picture_resource {
                            return Err("inconsistent AVC previous resource");
                        }
                    }
                    if decode.p_next.is_null()
                        || (*decode.p_next.cast::<vk::BaseInStructure>()).s_type
                            != vk::StructureType::VIDEO_DECODE_H264_PICTURE_INFO_KHR
                    {
                        return Err("missing AVC decode chain");
                    }
                    let codec = &*decode.p_next.cast::<vk::VideoDecodeH264PictureInfoKHR>();
                    let pic = codec
                        .p_std_picture_info
                        .as_ref()
                        .ok_or("missing AVC decode picture")?;
                    if pic.frame_num != i % 16
                        || pic.PicOrderCnt != [2 * i32::from(i); 2]
                        || pic.flags.IdrPicFlag() != u32::from(i == 0)
                        || codec.slice_count as usize != frame.packet.offsets.len()
                        || codec.p_slice_offsets.as_ref() != Some(&0)
                    {
                        return Err("wrong AVC decode picture");
                    }
                }
                Ok(())
            },
        )?;
        queue.check(&resources, frame, layout, i)?;
        // SAFETY: all comparisons belong to the same local mock dispatch.
        unsafe {
            let mode = usize::from(output != dpb);
            queue::compare_avc(&mut staged[mode], &resources, frame, planes, i, false)?;
            if mode == 0 && i < 16 {
                queue::compare_avc(&mut staged[2], &resources, frame, planes, i, false)?;
            } else if mode == 0 && i == 16 {
                let omitted =
                    queue::compare_avc(&mut staged[2], &resources, frame, planes, i, true);
                if omitted != Err("readback pixel mismatch") || staged[2].pending() {
                    return Err("AVC missing copy not detected at frame number wrap");
                }
            }
        }
    }
    Ok(())
}
