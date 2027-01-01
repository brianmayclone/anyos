// SPDX-License-Identifier: MIT
//! DXVA short slices for the single-reference, POC type 2 AVC path.
use super::{AvcChain, Config, Profile, Result};
use crate::{packet::DxvaPacket, sequence::DxvaAvcPicture};

pub struct DxvaAvcFrame {
    pub picture: DxvaAvcPicture,
    pub packet: DxvaPacket,
}

/// Surface indices 0 and 1 alternate. Submit in order and discard this
/// chain after any failed submission. Rejected samples do not advance it.
pub struct DxvaAvcChain {
    chain: AvcChain,
    template: DxvaAvcPicture,
    feedback: u32,
}

impl DxvaAvcChain {
    pub fn start(config: &Config<'_>, sample: &[u8]) -> Result<(Self, DxvaAvcFrame)> {
        let (chain, first) = AvcChain::start(config, sample, 1)?;
        let template = chain.parameters.dxva_template(first.setup, 1)?;
        let frame = DxvaAvcFrame {
            picture: template.clone(),
            packet: DxvaPacket::from_mp4(Profile::AvcHigh, sample, config.length_size)?,
        };
        Ok((
            Self {
                chain,
                template,
                feedback: 1,
            },
            frame,
        ))
    }

    pub fn push(&mut self, sample: &[u8]) -> Result<DxvaAvcFrame> {
        // Finish all fallible DXVA allocation before changing reference state.
        let feedback = self
            .feedback
            .checked_add(1)
            .ok_or("DXVA feedback overflow")?;
        let packet = DxvaPacket::from_mp4(Profile::AvcHigh, sample, self.chain.length_size)?;
        let slot = self.chain.slot;
        let previous = self.chain.last;
        let frame = self.chain.push(sample, 1)?;
        let mut picture = self.template.clone();
        let p = &mut picture.parameters;
        p[4] = frame.setup;
        p[7] &= 0x7f; // clear IntraPicFlag, keep RefPicFlag
        p[12..16].copy_from_slice(&feedback.to_le_bytes());
        p[16] = slot;
        for field in 0..2 {
            let at = field * 4;
            p[32 + at..36 + at].copy_from_slice(&frame.picture.PicOrderCnt[field].to_le_bytes());
            p[40 + at..44 + at].copy_from_slice(&previous.PicOrderCnt[field].to_le_bytes());
        }
        // FrameNumList wraps with frame_num. Field order counts do not.
        p[176..178].copy_from_slice(&previous.frame_num.to_le_bytes());
        p[208..212].copy_from_slice(&3u32.to_le_bytes()); // both fields of reference 0
        p[214..216].copy_from_slice(&frame.picture.frame_num.to_le_bytes());
        self.feedback = feedback;
        Ok(DxvaAvcFrame { picture, packet })
    }
}
