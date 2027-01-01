// SPDX-License-Identifier: MIT
//! Packed DXVA_PicParams_HEVC for the first Main or Main10 IDR.
use super::{HevcParameters, Idr, Result};

impl Idr<'_> {
    /// Build the picture buffer only. The caller supplies the output surface
    /// and a nonzero feedback number, and owns the separate short slices.
    pub fn dxva_hevc_picture(&self, surface_index: u8, feedback: u32) -> Result<[u8; 232]> {
        self.hevc_parameters()?
            .dxva_idr(self, surface_index, feedback)
    }
}

impl HevcParameters {
    pub(super) fn dxva_idr(
        &self,
        idr: &Idr<'_>,
        surface_index: u8,
        feedback: u32,
    ) -> Result<[u8; 232]> {
        if surface_index >= 127 || feedback == 0 {
            return Err("invalid DXVA surface or feedback number");
        }
        // Check the identifiers, every slice and the IDR NAL type before
        // assuming an empty reference history and zero picture order count.
        idr.hevc_picture(self)?;
        self.with_records(|_, s, p| {
            let mut out = [0u8; 232];
            let shift = 3 + s.log2_min_luma_coding_block_size_minus3;
            // SPS validation bounds both coded dimensions and checks alignment.
            let width = (s.pic_width_in_luma_samples >> shift) as u16;
            let height = (s.pic_height_in_luma_samples >> shift) as u16;
            out[..2].copy_from_slice(&width.to_le_bytes());
            out[2..4].copy_from_slice(&height.to_le_bytes());
            let format = (s.chroma_format_idc as u16)
                | (u16::from(s.bit_depth_luma_minus8) << 3)
                | (u16::from(s.bit_depth_chroma_minus8) << 6)
                | (u16::from(s.log2_max_pic_order_cnt_lsb_minus4) << 9);
            out[4..6].copy_from_slice(&format.to_le_bytes());
            out[6] = surface_index;
            out[7] = self.dpb().max_dec_pic_buffering_minus1[0];
            out[8] = s.log2_min_luma_coding_block_size_minus3;
            out[9] = s.log2_diff_max_min_luma_coding_block_size;
            out[10] = s.log2_min_luma_transform_block_size_minus2;
            out[11] = s.log2_diff_max_min_luma_transform_block_size;
            out[12] = s.max_transform_hierarchy_depth_inter;
            out[13] = s.max_transform_hierarchy_depth_intra;
            out[16] = p.num_ref_idx_l0_default_active_minus1;
            out[17] = p.num_ref_idx_l1_default_active_minus1;
            out[18] = p.init_qp_minus26 as u8;

            // The SPS/PPS parsers exclude scaling lists, PCM, SPS reference
            // sets, tiles and slice header extensions. Leave those fields zero.
            let f = &p.flags;
            let tools = (s.flags.amp_enabled_flag() << 1)
                | (s.flags.sample_adaptive_offset_enabled_flag() << 2)
                | (s.flags.sps_temporal_mvp_enabled_flag() << 18)
                | (s.flags.strong_intra_smoothing_enabled_flag() << 19)
                | (f.dependent_slice_segments_enabled_flag() << 20)
                | (f.output_flag_present_flag() << 21)
                | (u32::from(p.num_extra_slice_header_bits) << 22)
                | (f.sign_data_hiding_enabled_flag() << 25)
                | (f.cabac_init_present_flag() << 26);
            let properties = f.constrained_intra_pred_flag()
                | (f.transform_skip_enabled_flag() << 1)
                | (f.cu_qp_delta_enabled_flag() << 2)
                | (f.pps_slice_chroma_qp_offsets_present_flag() << 3)
                | (f.weighted_pred_flag() << 4)
                | (f.weighted_bipred_flag() << 5)
                | (f.transquant_bypass_enabled_flag() << 6)
                | (f.entropy_coding_sync_enabled_flag() << 8)
                | (f.pps_loop_filter_across_slices_enabled_flag() << 11)
                | (f.deblocking_filter_override_enabled_flag() << 12)
                | (f.pps_deblocking_filter_disabled_flag() << 13)
                | (f.lists_modification_present_flag() << 14)
                | (7 << 16); // IRAP, IDR and intra
            out[24..28].copy_from_slice(&tools.to_le_bytes());
            out[28..32].copy_from_slice(&properties.to_le_bytes());
            out[32] = p.pps_cb_qp_offset as u8;
            out[33] = p.pps_cr_qp_offset as u8;
            out[116] = p.diff_cu_qp_delta_depth;
            out[117] = p.pps_beta_offset_div2 as u8;
            out[118] = p.pps_tc_offset_div2 as u8;
            out[119] = p.log2_parallel_merge_level_minus2;
            out[124..139].fill(0xff); // RefPicList
            out[200..224].fill(0xff); // StCurrBefore, StCurrAfter, LtCurr
            out[228..].copy_from_slice(&feedback.to_le_bytes());
            Ok(out)
        })
    }
}
