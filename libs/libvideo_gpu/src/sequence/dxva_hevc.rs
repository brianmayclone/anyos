// SPDX-License-Identifier: MIT
//! Packed DXVA_PicParams_HEVC for Main and Main10 pictures.
use super::{HevcParameters, HevcReferences, Idr, Result};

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
        // Check the identifiers, every slice and the IDR NAL type before
        // assuming an empty reference history and zero picture order count.
        idr.hevc_picture(self)?;
        self.dxva_template(surface_index, feedback, 7)
    }

    fn dxva_template(&self, surface_index: u8, feedback: u32, flags: u32) -> Result<[u8; 232]> {
        if surface_index >= 127 || feedback == 0 {
            return Err("invalid DXVA surface or feedback number");
        }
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
                | (flags << 16); // IRAP, IDR and intra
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

impl HevcReferences {
    /// Build a DXVA picture from a single-slice plan. Use the same parameter
    /// set as HevcOrder and preserve the referenced array layers until completion.
    pub fn dxva_picture(&self, params: &HevcParameters, feedback: u32) -> Result<[u8; 232]> {
        let cmd = self.command.as_ref().ok_or("missing HEVC picture")?;
        let seq = params.sequence();
        let ids = params.with_records(|v, s, p| {
            [
                v.vps_video_parameter_set_id,
                s.sps_seq_parameter_set_id,
                p.pps_pic_parameter_set_id,
            ]
        });
        if cmd.ids != ids
            || cmd.profile != seq.profile
            || cmd.extent.width != seq.coded_width
            || cmd.extent.height != seq.coded_height
        {
            return Err("DXVA HEVC parameters changed");
        }
        let flags = match cmd.kind {
            19 | 20 => 7,
            16..=18 | 21 => 5,
            _ => 0,
        };
        let mut out = params.dxva_template(0, feedback, flags)?;
        self.write_dxva_refs(&mut out, params.dpb().max_dec_pic_buffering_minus1[0] + 1)?;
        Ok(out)
    }

    pub(super) fn write_dxva_refs(&self, out: &mut [u8; 232], layers: u8) -> Result<()> {
        let current = self.reconstruction.ok_or("skipped DXVA HEVC picture")?;
        if layers > 16
            || current >= layers
            || self.setup.is_some_and(|s| s != current)
            || self.retained[current as usize] != self.setup.map(|_| self.poc)
        {
            return Err("invalid DXVA HEVC reconstruction layer");
        }
        out[6] = current;
        out[20..22].copy_from_slice(&self.set_bits.to_le_bytes());
        out[120..124].copy_from_slice(&self.poc.to_le_bytes());
        // DXVA uses compact table indices in the two current sets. Only
        // RefPicList itself stores texture array layers.
        let mut used = [false; 16];
        used[current as usize] = true;
        let mut count = 0usize;
        for (base, list) in [(200, self.before), (208, self.after)] {
            let mut previous = self.poc;
            for (i, layer) in list.into_iter().enumerate() {
                if layer == 0xff {
                    continue;
                }
                let poc = self
                    .reference_poc(layer)
                    .ok_or("missing DXVA HEVC reference")?;
                if (i > 0 && list[i - 1] == 0xff)
                    || (base == 200 && poc >= previous)
                    || (base == 208 && poc <= previous)
                    || layer >= layers
                    || used[layer as usize]
                    || self.retained[layer as usize] != Some(poc)
                {
                    return Err("invalid DXVA HEVC reference layer");
                }
                previous = poc;
                used[layer as usize] = true;
                out[base + i] = count as u8;
                write_entry(out, count, layer, poc);
                count += 1;
            }
        }
        // Keep short-term following references in the table even when the
        // current slice does not use them (e.g. leading pictures after CRA).
        for (index, &poc) in self.retained.iter().enumerate() {
            if used[index] {
                continue;
            }
            if self.reference_poc(index as u8).is_some() {
                return Err("incomplete DXVA HEVC reference set");
            }
            if let Some(poc) = poc {
                if index >= layers as usize {
                    return Err("missing DXVA HEVC layer");
                }
                write_entry(out, count, index as u8, poc);
                count += 1;
            }
        }
        Ok(())
    }
}

// One of at most 16 distinct layers is reserved for reconstruction.
fn write_entry(out: &mut [u8; 232], index: usize, layer: u8, poc: i32) {
    out[124 + index] = layer;
    let offset = 140 + 4 * index;
    out[offset..offset + 4].copy_from_slice(&poc.to_le_bytes());
}
