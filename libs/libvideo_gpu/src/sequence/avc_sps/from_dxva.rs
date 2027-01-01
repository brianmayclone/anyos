// SPDX-License-Identifier: MIT
//! Recover the subset of AVC High parameter sets carried by DXVA IDR buffers.
use super::{AvcParameters, Pps, Profile, Result, Sequence, Sps, StdVideoH264SpsFlags};
use ash::vk::native::StdVideoH264PpsFlags;
use core::ptr;

fn fits_level(p: &[u8; 1040], level_idc: u32) -> bool {
    let cols = u32::from(u16::from_le_bytes([p[0], p[1]])) + 1;
    let rows = u32::from(u16::from_le_bytes([p[2], p[3]])) + 1;
    // H.264 Annex A, MaxFS and MaxDpbMbs in macroblocks. Check axis
    // limits before multiplying the two untrusted 16-bit sizes plus one.
    let (max_fs, max_dpb) = match level_idc {
        0 => (99, 396),
        1 => (396, 900),
        2..=4 => (396, 2376),
        5 => (792, 4752),
        6..=7 => (1620, 8100),
        8 => (3600, 18000),
        9 => (5120, 20480),
        10..=11 => (8192, 32768),
        12 => (8704, 34816),
        13 => (22080, 110400),
        14..=15 => (36864, 184320),
        16..=18 => (139264, 696320),
        _ => return false,
    };
    let axis = cols.max(rows);
    axis <= 4096
        && axis * axis <= 8 * max_fs
        && cols * rows <= max_fs
        && cols * rows * u32::from(p[5]) <= max_dpb
}

impl crate::sequence::DxvaAvcIdr {
    /// DXVA omits level_idc. Derive a lower bound for parsing from the
    /// MinLumaBipredSize8x8 flag, frame size and DPB occupancy. This does
    /// not establish an encoder level, bitrate or playback rate.
    pub fn minimum_level(p: &[u8; 1040]) -> Option<u32> {
        (0..=18).find(|&level| (level >= 8) == (p[7] & 0x40 != 0) && fits_level(p, level))
    }
}

impl AvcParameters {
    // DXVA omits the SPS identifier, level, visible crop and PPS identifier.
    // The caller supplies the dense StdVideo level and the PPS ID from the
    // slice. This isolated parameter pair uses SPS 0 without a VUI.
    pub(in crate::sequence) fn from_dxva(
        p: &[u8; 1040],
        matrix: &[u8; 224],
        pps_id: u8,
        level_idc: u32,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let feedback = u32::from_le_bytes([p[12], p[13], p[14], p[15]]);
        if p[4] >= 127 || feedback == 0 || !(1..=16).contains(&p[5]) {
            return Err("invalid DXVA AVC reference IDR");
        }
        let cols = u32::from(u16::from_le_bytes([p[0], p[1]])) + 1;
        let rows = u32::from(u16::from_le_bytes([p[2], p[3]])) + 1;
        let coded_width = cols * 16;
        let coded_height = rows * 16;
        if width == 0
            || height == 0
            || (width | height) & 1 != 0
            || width > coded_width
            || height > coded_height
            || coded_width - width >= 16
            || coded_height - height >= 16
        {
            return Err("invalid DXVA AVC visible extent");
        }

        if !fits_level(p, level_idc) {
            return Err("DXVA AVC extent or references exceed level");
        }
        if p[216] > 12 || !matches!(p[217], 0 | 2) || p[218] > 12 || (p[217] == 2 && p[218] != 0) {
            return Err("unsupported DXVA AVC frame numbering");
        }
        let weighted_bipred_idc = u32::from((p[7] >> 1) & 3);
        if weighted_bipred_idc == 3
            || p[173] > 31
            || p[174] > 31
            || !(-26..=25).contains(&(p[168] as i8))
            || !(-26..=25).contains(&(p[172] as i8))
            || !(-12..=12).contains(&(p[169] as i8))
            || !(-12..=12).contains(&(p[170] as i8))
        {
            return Err("invalid DXVA AVC PPS values");
        }
        let mut flags = StdVideoH264SpsFlags {
            _bitfield_align_1: [],
            _bitfield_1: Default::default(),
            __bindgen_padding_0: 0,
        };
        flags.set_frame_mbs_only_flag(1);
        flags.set_direct_8x8_inference_flag(u32::from(p[220]));
        flags.set_frame_cropping_flag(u32::from(width != coded_width || height != coded_height));
        let sps = Sps {
            flags,
            profile_idc: 100,
            level_idc,
            chroma_format_idc: 1,
            seq_parameter_set_id: 0,
            bit_depth_luma_minus8: 0,
            bit_depth_chroma_minus8: 0,
            log2_max_frame_num_minus4: p[216],
            pic_order_cnt_type: u32::from(p[217]),
            offset_for_non_ref_pic: 0,
            offset_for_top_to_bottom_field: 0,
            log2_max_pic_order_cnt_lsb_minus4: p[218],
            num_ref_frames_in_pic_order_cnt_cycle: 0,
            max_num_ref_frames: p[5],
            reserved1: 0,
            pic_width_in_mbs_minus1: cols - 1,
            pic_height_in_map_units_minus1: rows - 1,
            frame_crop_left_offset: 0,
            frame_crop_top_offset: 0,
            frame_crop_right_offset: (coded_width - width) / 2,
            frame_crop_bottom_offset: (coded_height - height) / 2,
            reserved2: 0,
            pOffsetForRefFrame: ptr::null(),
            pScalingLists: ptr::null(),
            pSequenceParameterSetVui: ptr::null(),
        };
        let mut flags = StdVideoH264PpsFlags {
            _bitfield_align_1: [],
            _bitfield_1: Default::default(),
            __bindgen_padding_0: [0; 3],
        };
        flags.set_constrained_intra_pred_flag(u32::from(p[6] >> 7));
        flags.set_weighted_pred_flag(u32::from(p[7] & 1));
        flags.set_transform_8x8_mode_flag(u32::from((p[7] >> 5) & 1));
        flags.set_entropy_coding_mode_flag(u32::from(p[221]));
        flags.set_bottom_field_pic_order_in_frame_present_flag(u32::from(p[222]));
        flags.set_deblocking_filter_control_present_flag(u32::from(p[225]));
        flags.set_redundant_pic_cnt_present_flag(u32::from(p[226]));
        let pps = Pps {
            flags,
            seq_parameter_set_id: 0,
            pic_parameter_set_id: pps_id,
            num_ref_idx_l0_default_active_minus1: p[173],
            num_ref_idx_l1_default_active_minus1: p[174],
            weighted_bipred_idc,
            pic_init_qp_minus26: p[172] as i8,
            pic_init_qs_minus26: p[168] as i8,
            chroma_qp_index_offset: p[169] as i8,
            second_chroma_qp_index_offset: p[170] as i8,
            pScalingLists: ptr::null(),
        };
        let sequence = Sequence {
            profile: Profile::AvcHigh,
            min_block_size: 16,
            id: 0,
            vps_id: None,
            coded_width,
            coded_height,
            left: 0,
            top: 0,
            width,
            height,
            bit_depth: 8,
        };
        let pair = Self {
            sps,
            pps,
            vui: None,
            sequence,
        };
        // Require canonical flags, empty history, no slice groups, zero
        // reserved fields and the entire inferred flat matrix.
        let encoded = pair.dxva_template(p[4], feedback)?;
        if &encoded.parameters != p || &encoded.matrix != matrix {
            return Err("unsupported DXVA AVC picture or scaling matrix");
        }
        Ok(pair)
    }
}
