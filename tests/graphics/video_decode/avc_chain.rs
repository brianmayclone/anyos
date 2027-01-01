// SPDX-License-Identifier: MIT
//! Cross-check the generated progressive AVC chain, including frame_num wrap.
use anyos_std::{fs, println};
use libvideo_gpu::{
    config::Config,
    sequence::{AvcChain, AvcFrame},
    vk::{self, Handle},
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
    check_scopes(&first, 0)?;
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
        check_scopes(&frame, i)?;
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
    println!("VIDEO AVC chain frames=19 wraps={} decoded=0", wraps);
    Ok(())
}

const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 128,
    height: 96,
};

// The caller checks these temporary chains inside with_coding_scope only.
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

fn check_scopes(frame: &AvcFrame, i: u16) -> Result<()> {
    let session = vk::VideoSessionKHR::from_raw(1);
    let params = vk::VideoSessionParametersKHR::from_raw(2);
    let input = vk::Buffer::from_raw(3);
    let dpb = vk::ImageView::from_raw(4);
    let active = u32::from(i != 0);
    for output in [dpb, vk::ImageView::from_raw(5)] {
        let layer = if output == dpb { u32::from(i % 2) } else { 0 };
        frame.with_coding_scope(session, params, input, output, dpb, 2, |begin, decode| {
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
        })??;
    }
    Ok(())
}
