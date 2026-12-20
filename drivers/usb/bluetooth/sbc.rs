// SPDX-License-Identifier: MIT
//! Packetize the mixer's 48 kHz stereo output without floating point or SIMD.
//! A2DP SBC, RTP dynamic payload type 96, up to 16 ms of audio per packet.
use super::avdtp::{FRAMES, FRAME_BYTES, MTU, SBC};
use bt_classic_sbc::{
    AllocationMethod, Blocks, ChannelMode, Config, Encoder, SamplingFrequency, Subbands,
};

pub struct Packets {
    encoder: Encoder,
    timestamp: u32,
    sequence: u16,
    ssrc: u32,
}

impl Packets {
    pub fn new(seed: u32) -> Option<Self> {
        let encoder = Encoder::new(Config {
            frequency: SamplingFrequency::Hz48000,
            channel_mode: ChannelMode::Stereo,
            blocks: Blocks::Sixteen,
            subbands: Subbands::Eight,
            allocation: AllocationMethod::Loudness,
            bitpool: SBC[3],
        })
        .ok()?;
        Some(Self {
            encoder,
            timestamp: seed.rotate_left(11),
            sequence: seed as u16,
            ssrc: seed,
        })
    }
    pub fn reset(&mut self) {
        self.encoder.reset()
    }
    pub fn packet(
        &mut self,
        handle: u16,
        cid: u16,
        pcm: &[u8],
        gain: u8,
        out: &mut [u8; MTU + 8],
    ) -> Option<usize> {
        if pcm.is_empty() || pcm.len() > 512 * FRAMES || pcm.len() % 4 != 0 {
            return None;
        }
        let n = pcm.len().div_ceil(512);
        let len = 13 + n * FRAME_BYTES;
        out[..2].copy_from_slice(&(handle | 0x2000).to_le_bytes());
        out[2..4].copy_from_slice(&((len + 4) as u16).to_le_bytes());
        out[4..6].copy_from_slice(&(len as u16).to_le_bytes());
        out[6..8].copy_from_slice(&cid.to_le_bytes());
        out[8..10].copy_from_slice(&[0x80, 96]);
        out[10..12].copy_from_slice(&self.sequence.to_be_bytes());
        out[12..16].copy_from_slice(&self.timestamp.to_be_bytes());
        out[16..20].copy_from_slice(&self.ssrc.to_be_bytes());
        out[20] = n as u8;
        for (src, dst) in pcm.chunks(512).zip(out[21..].chunks_exact_mut(FRAME_BYTES)) {
            let mut samples = [0i16; 256];
            for (p, s) in src.chunks_exact(2).zip(&mut samples) {
                *s = (i16::from_le_bytes([p[0], p[1]]) as i32 * gain.min(100) as i32 / 100) as i16;
            }
            if self.encoder.encode(&samples, dst).ok()? != FRAME_BYTES {
                return None;
            }
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add(128 * n as u32);
        Some(len + 8)
    }
}
