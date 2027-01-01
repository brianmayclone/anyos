// SPDX-License-Identifier: MIT
//! HEVC VUI for progressive 4:2:0. The SPS reader consumes the next flag.
use super::{Bits, Result};
use ash::vk::native::{StdVideoH265SequenceParameterSet, StdVideoH265SequenceParameterSetVui};

pub(super) fn parse(
    b: &mut Bits,
    sps: &StdVideoH265SequenceParameterSet,
) -> Result<StdVideoH265SequenceParameterSetVui> {
    // SAFETY: this Vulkan C record holds integers, bitfields and one nullable
    // raw pointer. No HRD record is attached.
    let mut v: StdVideoH265SequenceParameterSetVui = unsafe { core::mem::zeroed() };
    v.video_format = 5;
    v.colour_primaries = 2;
    v.transfer_characteristics = 2;
    v.matrix_coeffs = 2;
    let f = &mut v.flags;
    if b.take(1)? != 0 {
        f.set_aspect_ratio_info_present_flag(1);
        v.aspect_ratio_idc = b.take(8)?;
        match v.aspect_ratio_idc {
            0..=16 => {}
            255 => {
                v.sar_width = b.take(16)? as u16;
                v.sar_height = b.take(16)? as u16;
                if v.sar_width == 0 || v.sar_height == 0 {
                    return Err("invalid HEVC sample aspect ratio");
                }
            }
            _ => return Err("reserved HEVC aspect ratio"),
        }
    }
    if b.take(1)? != 0 {
        f.set_overscan_info_present_flag(1);
        f.set_overscan_appropriate_flag(b.take(1)?);
    }
    if b.take(1)? != 0 {
        f.set_video_signal_type_present_flag(1);
        v.video_format = b.take(3)? as u8;
        if v.video_format > 5 {
            return Err("reserved HEVC video format");
        }
        f.set_video_full_range_flag(b.take(1)?);
        if b.take(1)? != 0 {
            f.set_colour_description_present_flag(1);
            v.colour_primaries = b.take(8)? as u8;
            v.transfer_characteristics = b.take(8)? as u8;
            v.matrix_coeffs = b.take(8)? as u8;
        }
    }
    if b.take(1)? != 0 {
        f.set_chroma_loc_info_present_flag(1);
        v.chroma_sample_loc_type_top_field = b.ue(5)? as u8;
        v.chroma_sample_loc_type_bottom_field = b.ue(5)? as u8;
    }
    f.set_neutral_chroma_indication_flag(b.take(1)?);
    if b.take(1)? != 0 {
        return Err("HEVC field sequences unsupported");
    }
    f.set_frame_field_info_present_flag(b.take(1)?);
    if b.take(1)? != 0 {
        f.set_default_display_window_flag(1);
        v.def_disp_win_left_offset = b.ue(65535)? as u16;
        v.def_disp_win_right_offset = b.ue(65535)? as u16;
        v.def_disp_win_top_offset = b.ue(65535)? as u16;
        v.def_disp_win_bottom_offset = b.ue(65535)? as u16;
        // Both windows use chroma sample units and the display crop is
        // additional to the conformance crop. Keep the sum wide.
        let empty = |extent: u32, a: u32, b: u32, c: u16, d: u16| {
            2 * (a as u64 + b as u64 + c as u64 + d as u64) >= extent as u64
        };
        if empty(
            sps.pic_width_in_luma_samples,
            sps.conf_win_left_offset,
            sps.conf_win_right_offset,
            v.def_disp_win_left_offset,
            v.def_disp_win_right_offset,
        ) || empty(
            sps.pic_height_in_luma_samples,
            sps.conf_win_top_offset,
            sps.conf_win_bottom_offset,
            v.def_disp_win_top_offset,
            v.def_disp_win_bottom_offset,
        ) {
            return Err("empty HEVC display window");
        }
    }
    if b.take(1)? != 0 {
        f.set_vui_timing_info_present_flag(1);
        v.vui_num_units_in_tick = b.take(32)?;
        v.vui_time_scale = b.take(32)?;
        if v.vui_num_units_in_tick == 0 || v.vui_time_scale == 0 {
            return Err("invalid HEVC timing");
        }
        if b.take(1)? != 0 {
            f.set_vui_poc_proportional_to_timing_flag(1);
            v.vui_num_ticks_poc_diff_one_minus1 = b.ue(u32::MAX - 1)?;
        }
        if b.take(1)? != 0 {
            return Err("HEVC HRD unsupported");
        }
    }
    if b.take(1)? != 0 {
        f.set_bitstream_restriction_flag(1);
        f.set_tiles_fixed_structure_flag(b.take(1)?);
        f.set_motion_vectors_over_pic_boundaries_flag(b.take(1)?);
        f.set_restricted_ref_pic_lists_flag(b.take(1)?);
        v.min_spatial_segmentation_idc = b.ue(4095)? as u16;
        v.max_bytes_per_pic_denom = b.ue(16)? as u8;
        v.max_bits_per_min_cu_denom = b.ue(16)? as u8;
        v.log2_max_mv_length_horizontal = b.ue(15)? as u8;
        v.log2_max_mv_length_vertical = b.ue(15)? as u8;
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn bits(fields: &str) -> Bits {
        let mut bytes = Vec::new();
        for (i, bit) in fields.bytes().filter(|&b| b != b' ').enumerate() {
            if i % 8 == 0 {
                bytes.push(0);
            }
            *bytes.last_mut().unwrap() |= (bit - b'0') << (7 - i % 8);
        }
        Bits { bytes, at: 0 }
    }

    fn sequence() -> StdVideoH265SequenceParameterSet {
        // SAFETY: all fields are integral, bitfields or nullable pointers.
        let mut s: StdVideoH265SequenceParameterSet = unsafe { core::mem::zeroed() };
        s.pic_width_in_luma_samples = 128;
        s.pic_height_in_luma_samples = 96;
        s.conf_win_right_offset = 1;
        s
    }

    #[test]
    fn x265_square_pixels_and_timing() {
        let mut b = bits(concat!(
            "1 00000001 0 1 101 0 0 0 000 0 1 ",
            "00000000000000000000000000000001 ",
            "00000000000000000000000000000101 0 0 0 01"
        ));
        let v = parse(&mut b, &sequence()).unwrap();
        assert_eq!(v.aspect_ratio_idc, 1);
        assert_eq!(v.video_format, 5);
        assert_eq!((v.vui_num_units_in_tick, v.vui_time_scale), (1, 5));
        assert_eq!(v.flags.vui_timing_info_present_flag(), 1);
        assert!(v.pHrdParameters.is_null());
        assert_eq!(b.take(2).unwrap(), 1); // SPS extension flag and stop bit
    }

    #[test]
    fn display_window_and_restrictions() {
        let mut b = bits("0000 000 1 1 010 1 1 0 1 011 1 1 1 010 011");
        let v = parse(&mut b, &sequence()).unwrap();
        assert_eq!(v.def_disp_win_right_offset, 1);
        assert_eq!(v.log2_max_mv_length_vertical, 2);
        b.at = 0;
        let mut s = sequence();
        s.conf_win_right_offset = 63;
        assert!(parse(&mut b, &s).is_err());
    }

    #[test]
    fn rejects_fields_truncation_bad_timing_and_hrd() {
        for input in [
            "0000 010 0 0 0",
            "0000 000 0 1",
            "0000 000 0 1 00000000000000000000000000000000 00000000000000000000000000000101 0 0 0",
            "0000 000 0 1 00000000000000000000000000000001 00000000000000000000000000000101 0 1 0",
        ] {
            assert!(parse(&mut bits(input), &sequence()).is_err());
        }
    }
}
