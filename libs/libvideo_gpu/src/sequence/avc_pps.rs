// SPDX-License-Identifier: MIT
//! Convert the selected 8-bit AVC High PPS to an owned Vulkan record.
//! No borrowed scaling lists and no session update or decode submission.
use super::{Bits, Idr, Profile, Result};
use ash::vk::native::{StdVideoH264PictureParameterSet, StdVideoH264PpsFlags};

impl Idr<'_> {
    /// Slice groups and custom PPS scaling matrices are not supported yet.
    pub fn avc_pps(&self) -> Result<StdVideoH264PictureParameterSet> {
        if self.sequence.profile != Profile::AvcHigh || self.sequence.bit_depth != 8 {
            return Err("expected 8-bit AVC IDR");
        }
        parse(self.pps, self.pps_id, self.sequence.id)
    }
}

fn offset(b: &mut Bits, low: i64, high: i64) -> Result<i8> {
    let n = b.signed()?;
    if !(low..=high).contains(&n) {
        return Err("AVC PPS offset out of range");
    }
    Ok(n as i8)
}

pub(super) fn parse(
    nal: &[u8],
    pps_id: u32,
    sps_id: u32,
) -> Result<StdVideoH264PictureParameterSet> {
    if nal.is_empty() || nal[0] & 0x9f != 8 || nal[0] & 0x60 == 0 {
        return Err("invalid AVC PPS header");
    }
    let mut b = Bits::rbsp(&nal[1..])?;
    // The last one bit is the RBSP stop bit. Only zero padding up to
    // the next byte boundary is allowed after it.
    let last = *b.bytes.last().ok_or("empty AVC PPS")?;
    if last == 0 {
        return Err("missing AVC PPS stop bit");
    }
    let stop = b.bytes.len() * 8 - 1 - last.trailing_zeros() as usize;
    if b.ue(255)? != pps_id || b.ue(31)? != sps_id {
        return Err("AVC PPS identifier mismatch");
    }
    let mut flags = StdVideoH264PpsFlags {
        _bitfield_align_1: [],
        _bitfield_1: Default::default(),
        __bindgen_padding_0: [0; 3],
    };
    flags.set_entropy_coding_mode_flag(b.take(1)?);
    flags.set_bottom_field_pic_order_in_frame_present_flag(b.take(1)?);
    if b.ue(7)? != 0 {
        return Err("AVC slice groups unsupported");
    }
    let l0 = b.ue(31)? as u8;
    let l1 = b.ue(31)? as u8;
    flags.set_weighted_pred_flag(b.take(1)?);
    let weighted_bipred_idc = b.take(2)?;
    if weighted_bipred_idc == 3 {
        return Err("invalid AVC weighted biprediction");
    }
    let pic_init_qp_minus26 = offset(&mut b, -26, 25)?;
    let pic_init_qs_minus26 = offset(&mut b, -26, 25)?;
    let chroma_qp_index_offset = offset(&mut b, -12, 12)?;
    flags.set_deblocking_filter_control_present_flag(b.take(1)?);
    flags.set_constrained_intra_pred_flag(b.take(1)?);
    flags.set_redundant_pic_cnt_present_flag(b.take(1)?);
    let second_chroma_qp_index_offset = if b.at < stop {
        flags.set_transform_8x8_mode_flag(b.take(1)?);
        if b.take(1)? != 0 {
            return Err("AVC PPS scaling matrices unsupported");
        }
        offset(&mut b, -12, 12)?
    } else {
        chroma_qp_index_offset
    };
    if b.at != stop {
        return Err("invalid AVC PPS trailing bits");
    }
    Ok(StdVideoH264PictureParameterSet {
        flags,
        seq_parameter_set_id: sps_id as u8,
        pic_parameter_set_id: pps_id as u8,
        num_ref_idx_l0_default_active_minus1: l0,
        num_ref_idx_l1_default_active_minus1: l1,
        weighted_bipred_idc,
        pic_init_qp_minus26,
        pic_init_qs_minus26,
        chroma_qp_index_offset,
        second_chroma_qp_index_offset,
        pScalingLists: core::ptr::null(),
    })
}
