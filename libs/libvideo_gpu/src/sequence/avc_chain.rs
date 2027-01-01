// SPDX-License-Identifier: MIT
//! Progressive AVC with one short-term reference and POC type 2.
//! An IDR starts a new chain. Only consecutive reference P pictures follow.
use super::{avc_picture::check_qp, AvcParameters, Bits, Config, Profile, Result};
use crate::packet::Packet;
use ash::vk::native::{
    StdVideoDecodeH264PictureInfo as Picture, StdVideoDecodeH264ReferenceInfo as Reference,
    StdVideoDecodeH264ReferenceInfoFlags as Flags, StdVideoH264PictureParameterSet as Pps,
    StdVideoH264SequenceParameterSet as Sps,
};

mod command;
mod dxva;
pub use dxva::{DxvaAvcChain, DxvaAvcFrame};
#[cfg(test)]
mod dxva_tests;
#[cfg(test)]
mod tests;

pub struct AvcFrame {
    pub(crate) sequence: super::Sequence,
    pub(crate) modulus: u32,
    pub packet: Packet,
    pub picture: Picture,
    pub setup: u8,
    pub previous: Option<(u8, Reference)>,
}

pub struct AvcChain {
    parameters: AvcParameters,
    length_size: usize,
    last: Picture,
    modulus: u32,
    slot: u8,
    ended: bool,
}

fn supported(sps: &Sps, pps: &Pps) -> Result<()> {
    if sps.pic_order_cnt_type != 2
        || sps.max_num_ref_frames != 1
        || sps.flags.frame_mbs_only_flag() == 0
        || sps.log2_max_frame_num_minus4 > 12
        || pps.seq_parameter_set_id != sps.seq_parameter_set_id
        || pps.flags.redundant_pic_cnt_present_flag() != 0
        || pps.flags.weighted_pred_flag() != 0
    {
        return Err("unsupported AVC prediction parameters");
    }
    Ok(())
}

fn parse_p(nal: &[u8], sps: &Sps, pps: &Pps) -> Result<u16> {
    supported(sps, pps)?;
    let (&header, payload) = nal.split_first().ok_or("missing AVC P slice")?;
    if header & 0x9f != 1 || header & 0x60 == 0 {
        return Err("expected AVC reference slice");
    }
    let mut b = Bits::prefix(payload, 32)?;
    if b.ue(0)? != 0
        || !matches!(b.ue(9)?, 0 | 5)
        || b.ue(255)? != u32::from(pps.pic_parameter_set_id)
    {
        return Err("expected single AVC P slice with selected PPS");
    }
    let number = b.take(4 + usize::from(sps.log2_max_frame_num_minus4))? as u16;
    let active_minus_one = if b.take(1)? != 0 {
        b.ue(31)?
    } else {
        u32::from(pps.num_ref_idx_l0_default_active_minus1)
    };
    // Default list 0, sliding window marking. A modified list or explicit
    // memory management would invalidate the one-picture history.
    if active_minus_one != 0 || b.take(1)? != 0 || b.take(1)? != 0 {
        return Err("unsupported AVC reference list or marking");
    }
    if pps.flags.entropy_coding_mode_flag() != 0 {
        b.ue(2)?;
    }
    check_qp(&mut b, pps)?;
    Ok(number)
}

pub(crate) fn reference(picture: &Picture) -> Reference {
    Reference {
        flags: Flags {
            _bitfield_align_1: [],
            _bitfield_1: Default::default(),
            __bindgen_padding_0: [0; 3],
        },
        FrameNum: picture.frame_num,
        reserved: 0,
        PicOrderCnt: picture.PicOrderCnt,
    }
}

impl AvcChain {
    pub fn start(config: &Config<'_>, sample: &[u8], alignment: u64) -> Result<(Self, AvcFrame)> {
        if config.profile != Profile::AvcHigh {
            return Err("expected AVC High");
        }
        let idr = config.idr(sample, alignment)?;
        let parameters = idr.avc_parameters()?;
        let modulus = parameters.with_records(|sps, pps| {
            supported(sps, pps)?;
            Ok(1u32 << (4 + sps.log2_max_frame_num_minus4))
        })?;
        let picture = idr.avc_picture(&parameters)?;
        let chain = Self {
            parameters,
            length_size: config.length_size,
            last: picture,
            modulus,
            slot: 0,
            ended: idr.packet.end_of_sequence || idr.packet.end_of_stream,
        };
        Ok((
            chain,
            AvcFrame {
                sequence: idr.sequence,
                modulus: modulus,
                packet: idr.packet,
                picture,
                setup: 0,
                previous: None,
            },
        ))
    }

    /// The caller must discard this speculative chain if decoding fails.
    /// A rejected packet leaves the previously accepted reference intact.
    pub fn push(&mut self, sample: &[u8], alignment: u64) -> Result<AvcFrame> {
        if self.ended {
            return Err("AVC sequence has ended");
        }
        let packet = Packet::from_mp4(Profile::AvcHigh, sample, self.length_size, alignment)?;
        if packet.offsets.as_slice() != [0] {
            return Err("expected one AVC P slice");
        }
        let nal = &packet.bytes[4..packet.payload_len];
        let number = self.parameters.with_records(|sps, pps| {
            let number = parse_p(nal, sps, pps)?;
            if u32::from(number) != (u32::from(self.last.frame_num) + 1) % self.modulus {
                return Err("unexpected AVC frame number");
            }
            Ok(number)
        })?;
        // Type 2 uses twice the unwrapped frame number for reference frames.
        let poc = self.last.PicOrderCnt[0]
            .checked_add(2)
            .ok_or("AVC picture order overflow")?;
        let mut picture = self.last;
        picture.flags.set_IdrPicFlag(0);
        picture.flags.set_is_intra(0);
        picture.frame_num = number;
        picture.idr_pic_id = 0;
        picture.PicOrderCnt = [poc; 2];
        let previous = Some((self.slot, reference(&self.last)));
        self.slot ^= 1;
        self.last = picture;
        self.ended = packet.end_of_sequence || packet.end_of_stream;
        Ok(AvcFrame {
            sequence: self.parameters.sequence,
            modulus: self.modulus,
            packet,
            picture,
            setup: self.slot,
            previous,
        })
    }
}
