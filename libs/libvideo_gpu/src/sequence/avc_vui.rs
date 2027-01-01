// SPDX-License-Identifier: MIT
//! AVC VUI syntax following vui_parameters_present_flag. The caller checks
//! the SPS stop bit and holds the returned Vulkan record for its entire use.
use super::{Bits, Result};
use ash::vk::native::{StdVideoH264SequenceParameterSetVui, StdVideoH264SpsVuiFlags};

pub(super) fn parse(b: &mut Bits, refs: u8) -> Result<StdVideoH264SequenceParameterSetVui> {
    let mut v = StdVideoH264SequenceParameterSetVui {
        flags: StdVideoH264SpsVuiFlags {
            _bitfield_align_1: [],
            _bitfield_1: Default::default(),
            __bindgen_padding_0: 0,
        },
        aspect_ratio_idc: 0,
        sar_width: 0,
        sar_height: 0,
        video_format: 5, // unspecified
        colour_primaries: 2,
        transfer_characteristics: 2,
        matrix_coefficients: 2,
        num_units_in_tick: 0,
        time_scale: 0,
        max_num_reorder_frames: 0,
        max_dec_frame_buffering: 0,
        chroma_sample_loc_type_top_field: 0,
        chroma_sample_loc_type_bottom_field: 0,
        reserved1: 0,
        pHrdParameters: core::ptr::null(),
    };
    if b.take(1)? != 0 {
        v.flags.set_aspect_ratio_info_present_flag(1);
        v.aspect_ratio_idc = b.take(8)?;
        match v.aspect_ratio_idc {
            0..=16 => {}
            255 => {
                v.sar_width = b.take(16)? as u16;
                v.sar_height = b.take(16)? as u16;
                if v.sar_width == 0 || v.sar_height == 0 {
                    return Err("invalid AVC sample aspect ratio");
                }
            }
            _ => return Err("reserved AVC aspect ratio"),
        }
    }
    if b.take(1)? != 0 {
        v.flags.set_overscan_info_present_flag(1);
        v.flags.set_overscan_appropriate_flag(b.take(1)?);
    }
    if b.take(1)? != 0 {
        v.flags.set_video_signal_type_present_flag(1);
        v.video_format = b.take(3)? as u8;
        if v.video_format > 5 {
            return Err("reserved AVC video format");
        }
        v.flags.set_video_full_range_flag(b.take(1)?);
        if b.take(1)? != 0 {
            v.flags.set_color_description_present_flag(1);
            v.colour_primaries = b.take(8)? as u8;
            v.transfer_characteristics = b.take(8)? as u8;
            v.matrix_coefficients = b.take(8)? as u8;
        }
    }
    if b.take(1)? != 0 {
        v.flags.set_chroma_loc_info_present_flag(1);
        v.chroma_sample_loc_type_top_field = b.ue(5)? as u8;
        v.chroma_sample_loc_type_bottom_field = b.ue(5)? as u8;
    }
    if b.take(1)? != 0 {
        v.flags.set_timing_info_present_flag(1);
        v.num_units_in_tick = b.take(32)?;
        v.time_scale = b.take(32)?;
        if v.num_units_in_tick == 0 || v.time_scale == 0 {
            return Err("invalid AVC timing");
        }
        v.flags.set_fixed_frame_rate_flag(b.take(1)?);
    }
    if b.take(1)? != 0 || b.take(1)? != 0 {
        return Err("AVC HRD unsupported");
    }
    b.take(1)?; // pic_struct_present_flag has no Vulkan VUI field
    if b.take(1)? != 0 {
        v.flags.set_bitstream_restriction_flag(1);
        b.take(1)?; // motion_vectors_over_pic_boundaries_flag
        b.ue(16)?; // max_bytes_per_pic_denom
        b.ue(16)?; // max_bits_per_mb_denom
        b.ue(16)?; // log2_max_mv_length_horizontal
        b.ue(16)?; // log2_max_mv_length_vertical
        v.max_num_reorder_frames = b.ue(16)? as u8;
        v.max_dec_frame_buffering = b.ue(16)? as u8;
        if v.max_dec_frame_buffering < refs.max(v.max_num_reorder_frames) {
            return Err("inconsistent AVC picture buffer limits");
        }
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::{parse, Bits};
    use alloc::vec::Vec;

    // Append an SPS stop bit and check that parse leaves it untouched.
    fn bits(fields: &str) -> Bits {
        let mut bytes = Vec::new();
        for (i, bit) in fields
            .bytes()
            .filter(|&b| b != b' ')
            .chain([b'1'])
            .enumerate()
        {
            if i % 8 == 0 {
                bytes.push(0);
            }
            *bytes.last_mut().unwrap() |= (bit - b'0') << (7 - i % 8);
        }
        Bits { bytes, at: 0 }
    }

    #[test]
    fn timing_and_buffer_restrictions() {
        let mut b = bits(concat!(
            "1 00000001 0 0 0 1 ",
            "00000000000000000000000000000001 ",
            "00000000000000000000000000001010 ",
            "1 00 0 1 1 1 1 0001011 0001011 011 00101"
        ));
        let v = parse(&mut b, 4).unwrap();
        assert_eq!(v.aspect_ratio_idc, 1);
        assert_eq!(v.flags.timing_info_present_flag(), 1);
        assert_eq!((v.num_units_in_tick, v.time_scale), (1, 10));
        assert_eq!(v.flags.fixed_frame_rate_flag(), 1);
        assert_eq!(v.flags.bitstream_restriction_flag(), 1);
        assert_eq!(
            (v.max_num_reorder_frames, v.max_dec_frame_buffering),
            (2, 4)
        );
        assert!(v.pHrdParameters.is_null());
        assert_eq!(b.take(1).unwrap(), 1);
        while b.bytes.pop().is_some() {
            b.at = 0;
            assert!(parse(&mut b, 4).is_err());
        }
    }

    #[test]
    fn extended_sar_and_colour_description() {
        let mut b = bits(concat!(
            "1 11111111 0000000000001100 0000000000001011 ",
            "11 1 101 1 1 00000001 00001101 00000001 ",
            "1 010 00110 0 00 1 0"
        ));
        let v = parse(&mut b, 1).unwrap();
        assert_eq!((v.sar_width, v.sar_height), (12, 11));
        assert_eq!(v.flags.overscan_appropriate_flag(), 1);
        assert_eq!(v.flags.video_full_range_flag(), 1);
        assert_eq!(v.flags.color_description_present_flag(), 1);
        assert_eq!(
            (
                v.colour_primaries,
                v.transfer_characteristics,
                v.matrix_coefficients
            ),
            (1, 13, 1)
        );
        assert_eq!(v.chroma_sample_loc_type_top_field, 1);
        assert_eq!(v.chroma_sample_loc_type_bottom_field, 5);
        assert_eq!(b.take(1).unwrap(), 1);
    }

    #[test]
    fn rejects_hrd_and_invalid_limits() {
        for fields in [
            "00000 1",
            "00000 01",
            "1 00010001",
            "001 110",
            "0001 00111",
            "00001 00000000000000000000000000000000 00000000000000000000000000001010 0 0000",
            "00000 00 0 1 1 1 1 1 1 00101 011", // reorder > buffer
            "00000 00 0 1 1 1 1 1 1 1 010",     // refs > buffer
            "00000 00 0 1 1 1 1 1 1 1 000010010", // buffer > 16
        ] {
            assert!(parse(&mut bits(fields), 2).is_err(), "{fields}");
        }
    }
}
