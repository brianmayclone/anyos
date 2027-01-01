// SPDX-License-Identifier: MIT
//! Packed dxva.h buffers for one progressive, short-term AVC High IDR.
use super::{AvcParameters, Idr, Result};
use ash::vk::native::StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_3_1 as LEVEL_31;

#[derive(Clone)]
pub struct DxvaAvcPicture {
    /// DXVA_PicParams_H264 in little-endian wire order.
    pub parameters: [u8; 1040],
    /// DXVA_Qmatrix_H264, six 4x4 and two 8x8 lists.
    pub matrix: [u8; 224],
}

impl Idr<'_> {
    /// The caller assigns a real output surface and nonzero feedback number.
    /// No driver calls or picture submission occur here.
    pub fn dxva_avc_picture(&self, surface_index: u8, feedback: u32) -> Result<DxvaAvcPicture> {
        if surface_index >= 127 || feedback == 0 {
            return Err("invalid DXVA surface or feedback number");
        }
        let pair = self.avc_parameters()?;
        // Checks every slice, including IDR identity, frame number and both
        // field order counts. All three numeric fields must be zero here.
        self.avc_picture(&pair)?;
        pair.dxva_template(surface_index, feedback)
    }
}

impl AvcParameters {
    pub(super) fn dxva_template(&self, surface_index: u8, feedback: u32) -> Result<DxvaAvcPicture> {
        self.with_records(|sps, pps| {
            if sps.flags.qpprime_y_zero_transform_bypass_flag() != 0 {
                return Err("DXVA AVC transform bypass unsupported");
            }
            let mut p = [0u8; 1040];
            // Progressive 8-bit 4:2:0. Use the coded size before cropping.
            p[0..2].copy_from_slice(&(sps.pic_width_in_mbs_minus1 as u16).to_le_bytes());
            p[2..4].copy_from_slice(&(sps.pic_height_in_map_units_minus1 as u16).to_le_bytes());
            p[4] = surface_index;
            p[5] = sps.max_num_ref_frames;
            let flags = (1 << 4) // chroma_format_idc
                | (1 << 6) // reference
                | (pps.flags.constrained_intra_pred_flag() << 7)
                | (pps.flags.weighted_pred_flag() << 8)
                | (pps.weighted_bipred_idc << 9)
                | (1 << 11) // consecutive macroblocks
                | (1 << 12) // frame only
                | (pps.flags.transform_8x8_mode_flag() << 13)
                | (u32::from(sps.level_idc >= LEVEL_31) << 14)
                | (1 << 15); // intra
            p[6..8].copy_from_slice(&(flags as u16).to_le_bytes());
            p[10..12].copy_from_slice(&3u16.to_le_bytes()); // standard DXVA mode
            p[12..16].copy_from_slice(&feedback.to_le_bytes());
            p[16..32].fill(0xff); // no prior reference surfaces
                                  // Current and reference field order counts remain zero.
            p[168] = pps.pic_init_qs_minus26 as u8;
            p[169] = pps.chroma_qp_index_offset as u8;
            p[170] = pps.second_chroma_qp_index_offset as u8;
            p[171] = 1; // ContinuationFlag
            p[172] = pps.pic_init_qp_minus26 as u8;
            p[173] = pps.num_ref_idx_l0_default_active_minus1;
            p[174] = pps.num_ref_idx_l1_default_active_minus1;
            // FrameNumList, reference masks and frame_num remain zero.
            p[216] = sps.log2_max_frame_num_minus4;
            p[217] = sps.pic_order_cnt_type as u8;
            p[218] = sps.log2_max_pic_order_cnt_lsb_minus4;
            p[220] = sps.flags.direct_8x8_inference_flag() as u8;
            p[221] = pps.flags.entropy_coding_mode_flag() as u8;
            p[222] = pps.flags.bottom_field_pic_order_in_frame_present_flag() as u8;
            p[225] = pps.flags.deblocking_filter_control_present_flag() as u8;
            p[226] = pps.flags.redundant_pic_cnt_present_flag() as u8;
            // Both parsers reject custom scaling matrices. Without either
            // scaling matrix present all weights are inferred as 16.
            Ok(DxvaAvcPicture {
                parameters: p,
                matrix: [16; 224],
            })
        })
    }
}
