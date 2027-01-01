// SPDX-License-Identifier: MIT
//! AVC High progressive parameter pairs. Keep pointers local to the API call.
use super::{avc_vui, Bits, Idr, Profile, Result, Sequence};
use ash::vk::native::{
    StdVideoH264PictureParameterSet as Pps, StdVideoH264SequenceParameterSet as Sps,
    StdVideoH264SequenceParameterSetVui as Vui, StdVideoH264SpsFlags,
};
use core::ptr;
mod from_dxva;

pub struct AvcParameters {
    sps: Sps,
    pps: Pps,
    vui: Option<Vui>,
    pub(crate) sequence: Sequence,
}

impl AvcParameters {
    pub fn vui(&self) -> Option<&Vui> {
        self.vui.as_ref()
    }

    /// The VUI pointer is valid only for the duration of this call.
    pub fn with_records<T>(&self, f: impl FnOnce(&Sps, &Pps) -> T) -> T {
        let mut sps = self.sps;
        if let Some(vui) = &self.vui {
            sps.pSequenceParameterSetVui = vui;
        }
        f(&sps, &self.pps)
    }
}

impl Idr<'_> {
    pub fn avc_parameters(&self) -> Result<AvcParameters> {
        let pps = self.avc_pps()?;
        if self.sps.is_empty() || self.sps[0] & 0x9f != 7 || self.sps[0] & 0x60 == 0 {
            return Err("invalid AVC SPS header");
        }
        let mut b = Bits::rbsp(&self.sps[1..])?;
        let (sequence, mut sps) = prefix(&mut b)?;
        if sequence != self.sequence
            || sps.level_idc == u32::MAX
            || sps.pic_order_cnt_type == 1
            || sps.flags.seq_scaling_matrix_present_flag() != 0
        {
            return Err("unsupported AVC SPS for StdVideo");
        }
        sps.flags.set_vui_parameters_present_flag(b.take(1)?);
        let vui = if sps.flags.vui_parameters_present_flag() != 0 {
            Some(avc_vui::parse(&mut b, sps.max_num_ref_frames)?)
        } else {
            None
        };
        let remaining = b.bytes.len() * 8 - b.at;
        if !(1..=8).contains(&remaining) || b.take(remaining)? != 1 << (remaining - 1) {
            return Err("invalid AVC SPS trailing bits");
        }
        Ok(AvcParameters {
            sps,
            pps,
            vui,
            sequence,
        })
    }
}

pub(super) fn prefix(b: &mut Bits) -> Result<(Sequence, Sps)> {
    if b.take(8)? != 100 {
        return Err("wrong AVC profile");
    }
    let constraints = b.take(8)?;
    let mut flags = StdVideoH264SpsFlags {
        _bitfield_align_1: [],
        _bitfield_1: Default::default(),
        __bindgen_padding_0: 0,
    };
    flags.set_constraint_set0_flag(constraints >> 7);
    flags.set_constraint_set1_flag((constraints >> 6) & 1);
    flags.set_constraint_set2_flag((constraints >> 5) & 1);
    flags.set_constraint_set3_flag((constraints >> 4) & 1);
    flags.set_constraint_set4_flag((constraints >> 3) & 1);
    flags.set_constraint_set5_flag((constraints >> 2) & 1);
    let level = b.take(8)?;
    // StdVideo uses a dense enumeration, unlike the bitstream.
    let level_idc = [
        10, 11, 12, 13, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52, 60, 61, 62,
    ]
    .iter()
    .position(|&n| n == level)
    .map_or(u32::MAX, |n| n as u32);
    let id = b.ue(31)?;
    if b.ue(3)? != 1 || b.ue(6)? != 0 || b.ue(6)? != 0 {
        return Err("expected 8-bit AVC 4:2:0");
    }
    flags.set_qpprime_y_zero_transform_bypass_flag(b.take(1)?);
    flags.set_seq_scaling_matrix_present_flag(b.take(1)?);
    if flags.seq_scaling_matrix_present_flag() != 0 {
        for list in 0..8 {
            if b.take(1)? == 0 {
                continue;
            }
            let mut next = 8;
            for _ in 0..if list < 6 { 16 } else { 64 } {
                if next == 0 {
                    break;
                }
                let delta = b.signed()?;
                if !(-128..=127).contains(&delta) {
                    return Err("AVC scaling list delta");
                }
                next = (next + delta).rem_euclid(256);
            }
        }
    }
    let log2_max_frame_num_minus4 = b.ue(12)? as u8;
    let pic_order_cnt_type = b.ue(2)?;
    let mut log2_max_pic_order_cnt_lsb_minus4 = 0;
    match pic_order_cnt_type {
        0 => {
            log2_max_pic_order_cnt_lsb_minus4 = b.ue(12)? as u8;
        }
        1 => {
            b.take(1)?;
            b.signed()?;
            b.signed()?;
            for _ in 0..b.ue(255)? {
                b.signed()?;
            }
        }
        _ => {}
    }
    let max_num_ref_frames = b.ue(16)? as u8;
    flags.set_gaps_in_frame_num_value_allowed_flag(b.take(1)?);
    let width = (b.ue(4095)? + 1) * 16;
    let height = (b.ue(4095)? + 1) * 16;
    if b.take(1)? == 0 {
        return Err("interlaced AVC unsupported");
    }
    flags.set_frame_mbs_only_flag(1);
    flags.set_direct_8x8_inference_flag(b.take(1)?);
    flags.set_frame_cropping_flag(b.take(1)?);
    let seq = b.geometry(
        id,
        width,
        height,
        Profile::AvcHigh,
        flags.frame_cropping_flag() != 0,
    )?;
    let record = Sps {
        flags,
        profile_idc: 100,
        level_idc,
        chroma_format_idc: 1,
        seq_parameter_set_id: id as u8,
        bit_depth_luma_minus8: 0,
        bit_depth_chroma_minus8: 0,
        log2_max_frame_num_minus4,
        pic_order_cnt_type,
        offset_for_non_ref_pic: 0,
        offset_for_top_to_bottom_field: 0,
        log2_max_pic_order_cnt_lsb_minus4,
        num_ref_frames_in_pic_order_cnt_cycle: 0,
        max_num_ref_frames,
        reserved1: 0,
        pic_width_in_mbs_minus1: width / 16 - 1,
        pic_height_in_map_units_minus1: height / 16 - 1,
        frame_crop_left_offset: seq.left / 2,
        frame_crop_top_offset: seq.top / 2,
        frame_crop_right_offset: (width - seq.left - seq.width) / 2,
        frame_crop_bottom_offset: (height - seq.top - seq.height) / 2,
        reserved2: 0,
        pOffsetForRefFrame: ptr::null(),
        pScalingLists: ptr::null(),
        pSequenceParameterSetVui: ptr::null(),
    };
    Ok((seq, record))
}
