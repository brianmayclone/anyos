// SPDX-License-Identifier: MIT
//! Main and Main 10 picture parameters without tiles or extension data.
use super::{Bits, Result};
use ash::vk::native::{StdVideoH265PictureParameterSet, StdVideoH265SequenceParameterSet};

fn offset(b: &mut Bits, low: i64, high: i64) -> Result<i8> {
    let n = b.signed()?;
    if !(low..=high).contains(&n) {
        return Err("HEVC PPS offset out of range");
    }
    Ok(n as i8)
}

pub(super) fn parse(
    b: &mut Bits,
    sps: &StdVideoH265SequenceParameterSet,
) -> Result<StdVideoH265PictureParameterSet> {
    // SAFETY: Vulkan's C record consists of integers, bitfields and nullable
    // raw pointers. Leave reserved fields zero and optional tables null.
    let mut p: StdVideoH265PictureParameterSet = unsafe { core::mem::zeroed() };
    p.pps_pic_parameter_set_id = b.ue(63)? as u8;
    p.pps_seq_parameter_set_id = b.ue(15)? as u8;
    if p.pps_seq_parameter_set_id != sps.sps_seq_parameter_set_id {
        return Err("HEVC PPS references another SPS");
    }
    p.sps_video_parameter_set_id = sps.sps_video_parameter_set_id;
    let depth = u32::from(sps.log2_diff_max_min_luma_coding_block_size);
    let log_ctb = depth + 3 + u32::from(sps.log2_min_luma_coding_block_size_minus3);
    if !(4..=6).contains(&log_ctb) {
        return Err("invalid HEVC coding tree size");
    }
    let f = &mut p.flags;
    f.set_dependent_slice_segments_enabled_flag(b.take(1)?);
    f.set_output_flag_present_flag(b.take(1)?);
    p.num_extra_slice_header_bits = b.take(3)? as u8;
    f.set_sign_data_hiding_enabled_flag(b.take(1)?);
    f.set_cabac_init_present_flag(b.take(1)?);
    p.num_ref_idx_l0_default_active_minus1 = b.ue(14)? as u8;
    p.num_ref_idx_l1_default_active_minus1 = b.ue(14)? as u8;
    p.init_qp_minus26 = offset(b, -26 - 6 * i64::from(sps.bit_depth_luma_minus8), 25)?;
    f.set_constrained_intra_pred_flag(b.take(1)?);
    f.set_transform_skip_enabled_flag(b.take(1)?);
    if b.take(1)? != 0 {
        f.set_cu_qp_delta_enabled_flag(1);
        p.diff_cu_qp_delta_depth = b.ue(depth)? as u8;
    }
    p.pps_cb_qp_offset = offset(b, -12, 12)?;
    p.pps_cr_qp_offset = offset(b, -12, 12)?;
    f.set_pps_slice_chroma_qp_offsets_present_flag(b.take(1)?);
    f.set_weighted_pred_flag(b.take(1)?);
    f.set_weighted_bipred_flag(b.take(1)?);
    f.set_transquant_bypass_enabled_flag(b.take(1)?);
    if b.take(1)? != 0 {
        return Err("HEVC tiles unsupported");
    }
    f.set_entropy_coding_sync_enabled_flag(b.take(1)?);
    f.set_pps_loop_filter_across_slices_enabled_flag(b.take(1)?);
    if b.take(1)? != 0 {
        f.set_deblocking_filter_control_present_flag(1);
        f.set_deblocking_filter_override_enabled_flag(b.take(1)?);
        if b.take(1)? != 0 {
            f.set_pps_deblocking_filter_disabled_flag(1);
        } else {
            p.pps_beta_offset_div2 = offset(b, -6, 6)?;
            p.pps_tc_offset_div2 = offset(b, -6, 6)?;
        }
    }
    if b.take(1)? != 0 {
        return Err("HEVC PPS scaling lists unsupported");
    }
    f.set_lists_modification_present_flag(b.take(1)?);
    p.log2_parallel_merge_level_minus2 = b.ue(log_ctb - 2)? as u8;
    if b.take(2)? != 0 {
        return Err("HEVC slice header or PPS extensions unsupported");
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    // x265 PPS after the two-byte NAL header.
    const PPS: [u8; 5] = [0xc1, 0x72, 0xb4, 0x22, 0x40];

    fn sequence() -> StdVideoH265SequenceParameterSet {
        // SAFETY: all fields are integral, bitfields or nullable pointers.
        let mut s: StdVideoH265SequenceParameterSet = unsafe { core::mem::zeroed() };
        s.sps_video_parameter_set_id = 3;
        s.log2_diff_max_min_luma_coding_block_size = 3;
        s
    }

    #[test]
    fn x265_pps_links_vps_and_leaves_stop_bit() {
        let mut s = sequence();
        for depth in [0, 2] {
            s.bit_depth_luma_minus8 = depth;
            let mut b = Bits::rbsp(&PPS).unwrap();
            let p = parse(&mut b, &s).unwrap();
            assert_eq!(p.sps_video_parameter_set_id, 3);
            assert_eq!(p.flags.weighted_pred_flag(), 1);
            assert_eq!(p.flags.cu_qp_delta_enabled_flag(), 1);
            assert_eq!(p.diff_cu_qp_delta_depth, 1);
            assert_eq!(b.at, 33);
            assert_eq!(b.take(1).unwrap(), 1);
        }
    }

    #[test]
    fn rejects_truncated_mismatched_and_unsupported_pps() {
        let mut s = sequence();
        for n in 0..PPS.len() {
            assert!(parse(&mut Bits::rbsp(&PPS[..n]).unwrap(), &s).is_err());
        }
        for index in [24, 28, 31, 32] {
            let mut p = PPS;
            p[index / 8] |= 128 >> (index % 8);
            assert!(parse(&mut Bits::rbsp(&p).unwrap(), &s).is_err());
        }
        s.sps_seq_parameter_set_id = 1;
        assert!(parse(&mut Bits::rbsp(&PPS).unwrap(), &s).is_err());
    }
}
