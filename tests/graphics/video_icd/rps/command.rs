// SPDX-License-Identifier: MIT
//! Inspect the temporary Vulkan descriptions for both output modes.
//! Handles are opaque labels. No dispatch functions or driver are involved.
use super::Result;
use ash::vk::{self, Handle};
use libvideo_gpu::sequence::HevcReferences;

// SAFETY: caller supplies a live H.265 slot from with_coding_scope.
unsafe fn slot(
    record: &vk::VideoReferenceSlotInfoKHR<'_>,
    layer: u8,
    poc: i32,
    dpb: vk::ImageView,
    unused: bool,
) -> Result<()> {
    let image = record
        .p_picture_resource
        .as_ref()
        .ok_or("missing HEVC slot image")?;
    let header = record
        .p_next
        .cast::<vk::BaseInStructure>()
        .as_ref()
        .ok_or("missing HEVC slot chain")?;
    if record.slot_index != i32::from(layer)
        || image.base_array_layer != u32::from(layer)
        || image.image_view_binding != dpb
        || header.s_type != vk::StructureType::VIDEO_DECODE_H265_DPB_SLOT_INFO_KHR
    {
        return Err("wrong HEVC slot binding");
    }
    let codec = &*record.p_next.cast::<vk::VideoDecodeH265DpbSlotInfoKHR>();
    let reference = codec
        .p_std_reference_info
        .as_ref()
        .ok_or("missing HEVC reference info")?;
    if reference.PicOrderCntVal != poc
        || reference.flags.unused_for_reference() != u32::from(unused)
        || reference.flags.used_for_long_term_reference() != 0
    {
        return Err("wrong HEVC slot POC or flags");
    }
    Ok(())
}

pub(super) fn check(plan: &HevcReferences, nal: u8, layers: u32, active: &[u8]) -> Result<()> {
    let dpb = vk::ImageView::from_raw(1);
    let target = plan.reconstruction_slot().ok_or("no HEVC target")?;
    let count = active.len() / 4;
    for output in [vk::ImageView::from_raw(2), dpb] {
        plan.with_coding_scope(
            vk::VideoSessionKHR::from_raw(3),
            vk::VideoSessionParametersKHR::from_raw(4),
            vk::Buffer::from_raw(5),
            output,
            dpb,
            layers,
            |begin, info| {
                let dst = info.dst_picture_resource;
                let layer = if output == dpb { u32::from(target) } else { 0 };
                if dst.image_view_binding != output
                    || dst.base_array_layer != layer
                    || begin.reference_slot_count as usize != count + 1
                    || info.reference_slot_count as usize != count
                    || begin.p_reference_slots.is_null()
                    || (count != 0 && info.p_reference_slots.is_null())
                {
                    return Err("wrong HEVC scope or destination");
                }
                // SAFETY: with_coding_scope owns the slot arrays, chained structs
                // and StdVideo data throughout this callback. No pointer escapes.
                unsafe {
                    let setup = info
                        .p_setup_reference_slot
                        .as_ref()
                        .ok_or("missing HEVC setup")?;
                    let unbound = &*begin.p_reference_slots;
                    if unbound.slot_index != -1
                        || unbound.p_picture_resource != setup.p_picture_resource
                    {
                        return Err("HEVC reconstruction already associated");
                    }
                    slot(setup, target, plan.poc, dpb, plan.setup.is_none())?;
                    let header = info
                        .p_next
                        .cast::<vk::BaseInStructure>()
                        .as_ref()
                        .ok_or("missing HEVC picture chain")?;
                    if header.s_type != vk::StructureType::VIDEO_DECODE_H265_PICTURE_INFO_KHR {
                        return Err("wrong HEVC picture chain");
                    }
                    let codec = &*info.p_next.cast::<vk::VideoDecodeH265PictureInfoKHR>();
                    let p = codec
                        .p_std_picture_info
                        .as_ref()
                        .ok_or("missing HEVC picture info")?;
                    if p.PicOrderCntVal != plan.poc
                        || p.NumBitsForSTRefPicSetInSlice != plan.set_bits
                        || p.NumDeltaPocsOfRefRpsIdx != 0
                        || p.flags.short_term_ref_pic_set_sps_flag() != 0
                        || p.flags.IdrPicFlag() != u32::from(matches!(nal, 19 | 20))
                        || p.flags.IrapPicFlag() != u32::from(nal >= 16)
                        || p.flags.IsReference() != u32::from(plan.setup.is_some())
                        || p.RefPicSetStCurrBefore != plan.before
                        || p.RefPicSetStCurrAfter != plan.after
                        || p.RefPicSetLtCurr != [0xff; 8]
                        || codec.slice_segment_count != 1
                        || codec.p_slice_segment_offsets.as_ref() != Some(&0)
                    {
                        return Err("HEVC StdVideo picture disagrees with plan");
                    }
                    let indices = plan
                        .before
                        .into_iter()
                        .chain(plan.after)
                        .filter(|&s| s != 0xff);
                    for (i, (index, bytes)) in indices.zip(active.chunks_exact(4)).enumerate() {
                        let poc = i32::from_le_bytes(bytes.try_into().unwrap());
                        slot(&*begin.p_reference_slots.add(i + 1), index, poc, dpb, false)?;
                        slot(&*info.p_reference_slots.add(i), index, poc, dpb, false)?;
                    }
                }
                Ok(())
            },
        )??;
    }
    Ok(())
}
