// SPDX-License-Identifier: MIT
//! Single-layer HEVC parameter records for a first IDR. Raw links are
//! installed on local copies only while calling the Vulkan API.
use super::{hevc_pps, hevc_vui, Bits, Idr, Profile, Result, Sequence};
use ash::vk::native::{
    StdVideoH265DecPicBufMgr as Dpb, StdVideoH265PictureParameterSet as Pps,
    StdVideoH265ProfileTierLevel as Tier, StdVideoH265SequenceParameterSet as Sps,
    StdVideoH265SequenceParameterSetVui as Vui, StdVideoH265VideoParameterSet as Vps,
};

pub(super) struct Prefix {
    pub sequence: Sequence,
    sps: Sps,
    tier: Tier,
    dpb: Dpb,
}

pub struct HevcParameters {
    prefix: Prefix,
    vps: Vps,
    vps_tier: Tier,
    vps_dpb: Dpb,
    pps: Pps,
    vui: Option<Vui>,
}

impl HevcParameters {
    pub fn sequence(&self) -> Sequence {
        self.prefix.sequence
    }
    pub fn vui(&self) -> Option<&Vui> {
        self.vui.as_ref()
    }
    pub fn tier(&self) -> &Tier {
        &self.prefix.tier
    }
    pub fn dpb(&self) -> &Dpb {
        &self.prefix.dpb
    }
    /// All pointers into the owned data are valid during this call.
    pub fn with_records<T>(&self, f: impl FnOnce(&Vps, &Sps, &Pps) -> T) -> T {
        let mut vps = self.vps;
        vps.pProfileTierLevel = &self.vps_tier;
        vps.pDecPicBufMgr = &self.vps_dpb;
        let mut sps = self.prefix.sps;
        sps.pProfileTierLevel = self.tier();
        sps.pDecPicBufMgr = self.dpb();
        if let Some(vui) = self.vui() {
            sps.pSequenceParameterSetVui = vui;
        }
        f(&vps, &sps, &self.pps)
    }
}

fn tier(b: &mut Bits, layers: usize) -> Result<Tier> {
    // SAFETY: StdVideo tier fields are unsigned integers and bitfields.
    let mut t: Tier = unsafe { core::mem::zeroed() };
    if b.take(2)? != 0 {
        return Err("unsupported HEVC profile space");
    }
    t.flags.set_general_tier_flag(b.take(1)?);
    t.general_profile_idc = b.take(5)?;
    b.take(32)?; // compatibility flags
    t.flags.set_general_progressive_source_flag(b.take(1)?);
    t.flags.set_general_interlaced_source_flag(b.take(1)?);
    t.flags.set_general_non_packed_constraint_flag(b.take(1)?);
    t.flags.set_general_frame_only_constraint_flag(b.take(1)?);
    b.take(32)?;
    b.take(12)?;
    let level = b.take(8)?;
    t.general_level_idc = [30, 60, 63, 90, 93, 120, 123, 150, 153, 156, 180, 183, 186]
        .iter()
        .position(|&n| n == level)
        .map_or(u32::MAX, |v| v as u32);
    if layers != 0 {
        let mut flags = [0; 6];
        for flag in &mut flags[..layers] {
            *flag = b.take(2)?;
        }
        if b.take(2 * (8 - layers))? != 0 {
            return Err("invalid HEVC reserved bits");
        }
        for flag in &flags[..layers] {
            if flag & 2 != 0 {
                b.take(8)?;
                b.take(32)?;
                b.take(32)?;
                b.take(16)?;
            }
            if flag & 1 != 0 {
                b.take(8)?;
            }
        }
    }

    Ok(t)
}

pub(super) fn header(b: &mut Bits) -> Result<(u32, Tier, u32, usize, u32)> {
    let vps_id = b.take(4)?;
    let layers = b.take(3)? as usize;
    let nested = b.take(1)?;
    if layers > 6 || (layers == 0 && nested == 0) {
        return Err("invalid HEVC sublayers");
    }

    Ok((vps_id, tier(b, layers)?, b.ue(15)?, layers, nested))
}

fn ordering(b: &mut Bits, layers: usize, all: u32) -> Result<Dpb> {
    let mut d = Dpb {
        max_latency_increase_plus1: [0; 7],
        max_dec_pic_buffering_minus1: [0; 7],
        max_num_reorder_pics: [0; 7],
    };
    let mut prev = (0, 0);
    for i in (if all == 0 { layers } else { 0 })..=layers {
        let size = b.ue(15)?;
        let reorder = b.ue(size)?;
        if size < prev.0 || reorder < prev.1 {
            return Err("decreasing HEVC sublayer limits");
        }
        prev = (size, reorder);
        let latency = b.ue(u32::MAX - 1)?;
        for j in (if all == 0 { 0 } else { i })..=i {
            d.max_dec_pic_buffering_minus1[j] = size as u8;
            d.max_num_reorder_pics[j] = reorder as u8;
            d.max_latency_increase_plus1[j] = latency;
        }
    }
    Ok(d)
}

pub(super) fn prefix(b: &mut Bits, profile: Profile) -> Result<Prefix> {
    let (vps_id, tier, id, layers, nested) = header(b)?;
    let ten = profile == Profile::HevcMain10;
    if tier.general_profile_idc != if ten { 2 } else { 1 } {
        return Err("wrong HEVC profile");
    }
    if b.ue(3)? != 1 {
        return Err("expected HEVC 4:2:0");
    }
    let width = b.ue(65535)?;
    let height = b.ue(65535)?;
    let cropped = b.take(1)? != 0;
    let mut seq = b.geometry(id, width, height, profile, cropped)?;
    seq.vps_id = Some(vps_id);
    if b.ue(8)? + 8 != seq.bit_depth || b.ue(8)? + 8 != seq.bit_depth {
        return Err("wrong HEVC bit depth");
    }

    // SAFETY: integer fields, bitfields and nullable raw pointers only.
    let mut s: Sps = unsafe { core::mem::zeroed() };
    s.flags.set_sps_temporal_id_nesting_flag(nested);
    s.flags.set_conformance_window_flag(cropped as u32);
    s.sps_video_parameter_set_id = vps_id as u8;
    s.sps_seq_parameter_set_id = id as u8;
    s.sps_max_sub_layers_minus1 = layers as u8;
    s.chroma_format_idc = 1;
    s.pic_width_in_luma_samples = width;
    s.pic_height_in_luma_samples = height;
    s.conf_win_left_offset = seq.left / 2;
    s.conf_win_top_offset = seq.top / 2;
    s.conf_win_right_offset = (width - seq.left - seq.width) / 2;
    s.conf_win_bottom_offset = (height - seq.top - seq.height) / 2;
    s.bit_depth_luma_minus8 = (seq.bit_depth - 8) as u8;
    s.bit_depth_chroma_minus8 = s.bit_depth_luma_minus8;
    s.log2_max_pic_order_cnt_lsb_minus4 = b.ue(12)? as u8;
    let all = b.take(1)?;
    s.flags.set_sps_sub_layer_ordering_info_present_flag(all);
    let dpb = ordering(b, layers, all)?;
    let min_log2 = 3 + b.ue(3)?;
    let ctb_log2 = min_log2 + b.ue(3)?;
    if !(4..=6).contains(&ctb_log2) {
        return Err("invalid HEVC coding tree block size");
    }
    seq.min_block_size = 1 << min_log2;
    if (width | height) & (seq.min_block_size - 1) != 0 {
        return Err("unaligned HEVC coded extent");
    }

    s.log2_min_luma_coding_block_size_minus3 = (min_log2 - 3) as u8;
    s.log2_diff_max_min_luma_coding_block_size = (ctb_log2 - min_log2) as u8;
    Ok(Prefix {
        sequence: seq,
        sps: s,
        tier,
        dpb,
    })
}

fn payload(nal: &[u8], kind: u8) -> Result<Bits> {
    let bytes = nal
        .strip_prefix(&[kind << 1, 1])
        .ok_or("invalid HEVC parameter header")?;
    Bits::rbsp(bytes)
}

fn finish(b: &mut Bits) -> Result<()> {
    let n = b.bytes.len() * 8 - b.at;
    if !(1..=8).contains(&n) || b.take(n)? != 1 << (n - 1) {
        return Err("invalid HEVC parameter stop bit");
    }
    Ok(())
}

fn video(nal: &[u8], p: &Prefix) -> Result<(Vps, Tier, Dpb)> {
    let mut b = payload(nal, 32)?;
    // SAFETY: integer fields, bitfields and nullable raw pointers only.
    let mut v: Vps = unsafe { core::mem::zeroed() };
    v.vps_video_parameter_set_id = b.take(4)? as u8;
    if v.vps_video_parameter_set_id != p.sps.sps_video_parameter_set_id
        || b.take(2)? != 3
        || b.take(6)? != 0
        || b.take(3)? != 0
        || b.take(1)? != 1
        || b.take(16)? != 65535
    {
        return Err("expected single-layer HEVC VPS");
    }
    v.flags.set_vps_temporal_id_nesting_flag(1);
    let t = tier(&mut b, 0)?;
    if t.general_profile_idc != p.tier.general_profile_idc
        || t.general_level_idc != p.tier.general_level_idc
        || t.flags.general_tier_flag() != p.tier.flags.general_tier_flag()
    {
        return Err("incompatible HEVC VPS profile or level");
    }
    let all = b.take(1)?;
    v.flags.set_vps_sub_layer_ordering_info_present_flag(all);
    let d = ordering(&mut b, 0, all)?;
    if d.max_dec_pic_buffering_minus1[0] < p.dpb.max_dec_pic_buffering_minus1[0]
        || d.max_num_reorder_pics[0] < p.dpb.max_num_reorder_pics[0]
        || b.take(6)? != 0
        || b.ue(0)? != 0
    {
        return Err("invalid HEVC VPS layer limits");
    }
    if b.take(1)? != 0 {
        v.flags.set_vps_timing_info_present_flag(1);
        v.vps_num_units_in_tick = b.take(32)?;
        v.vps_time_scale = b.take(32)?;
        if v.vps_num_units_in_tick == 0 || v.vps_time_scale == 0 {
            return Err("invalid VPS timing");
        }
        if b.take(1)? != 0 {
            v.flags.set_vps_poc_proportional_to_timing_flag(1);
            v.vps_num_ticks_poc_diff_one_minus1 = b.ue(u32::MAX - 1)?;
        }
        b.ue(0)?; // no HRD
    }
    if b.take(1)? != 0 {
        return Err("HEVC VPS extension unsupported");
    }
    finish(&mut b)?;
    Ok((v, t, d))
}

fn complete(b: &mut Bits, s: &mut Sps) -> Result<Option<Vui>> {
    let min_cb = 3 + u32::from(s.log2_min_luma_coding_block_size_minus3);
    let ctb = min_cb + u32::from(s.log2_diff_max_min_luma_coding_block_size);
    let min_tb = 2 + b.ue((min_cb - 3).min(3))?;
    s.log2_min_luma_transform_block_size_minus2 = (min_tb - 2) as u8;
    s.log2_diff_max_min_luma_transform_block_size = b.ue(ctb.min(5) - min_tb)? as u8;
    s.max_transform_hierarchy_depth_inter = b.ue(ctb - min_tb)? as u8;
    s.max_transform_hierarchy_depth_intra = b.ue(ctb - min_tb)? as u8;
    if b.take(1)? != 0 {
        return Err("HEVC scaling lists unsupported");
    }
    s.flags.set_amp_enabled_flag(b.take(1)?);
    s.flags.set_sample_adaptive_offset_enabled_flag(b.take(1)?);
    if b.take(1)? != 0 || b.ue(64)? != 0 || b.take(1)? != 0 {
        return Err("HEVC PCM or SPS reference sets unsupported");
    }
    s.flags.set_sps_temporal_mvp_enabled_flag(b.take(1)?);
    s.flags.set_strong_intra_smoothing_enabled_flag(b.take(1)?);
    let vui = if b.take(1)? != 0 {
        s.flags.set_vui_parameters_present_flag(1);
        Some(hevc_vui::parse(b, s)?)
    } else {
        None
    };
    if b.take(1)? != 0 {
        return Err("HEVC SPS extension unsupported");
    }
    finish(b)?;
    Ok(vui)
}

impl Idr<'_> {
    pub fn hevc_parameters(&self) -> Result<HevcParameters> {
        if self.sequence.profile == Profile::AvcHigh {
            return Err("expected HEVC IDR");
        }
        let mut b = payload(self.sps, 33)?;
        let mut prefix = prefix(&mut b, self.sequence.profile)?;
        if prefix.sequence != self.sequence
            || self.vps_id != prefix.sequence.vps_id
            || prefix.sps.sps_max_sub_layers_minus1 != 0
            || prefix.tier.general_level_idc == u32::MAX
        {
            return Err("unsupported HEVC sequence");
        }
        let vui = complete(&mut b, &mut prefix.sps)?;
        let (vps, vps_tier, vps_dpb) = video(self.vps.ok_or("missing HEVC VPS")?, &prefix)?;
        let mut b = payload(self.pps, 34)?;
        let pps = hevc_pps::parse(&mut b, &prefix.sps)?;
        if u32::from(pps.pps_pic_parameter_set_id) != self.pps_id {
            return Err("wrong HEVC PPS");
        }
        finish(&mut b)?;
        Ok(HevcParameters {
            prefix,
            vps,
            vps_tier,
            vps_dpb,
            pps,
            vui,
        })
    }
}
