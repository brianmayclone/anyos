// SPDX-License-Identifier: MIT
//! Sequence geometry for progressive AVC High and single-layer HEVC 4:2:0.
//! Reads the SPS prefix only. This does not validate reference lists or VUI.
use super::{config::Config, Profile, Result};
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Sequence {
    pub id: u32,
    pub coded_width: u32,
    pub coded_height: u32,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
}

impl Config<'_> {
    /// Index in the record, not the SPS identifier encoded by the stream.
    pub fn sequence(&self, index: usize) -> Result<Sequence> {
        parse(self.profile, self.sps.get(index).ok_or("missing sequence")?)
    }
}

struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    // Remove emulation prevention only for reading syntax. The original
    // packet and configuration record remain byte-for-byte unchanged.
    fn rbsp(data: &[u8]) -> Result<Self> {
        if data.len() > u16::MAX as usize {
            return Err("oversized SPS");
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(data.len())
            .map_err(|_| "SPS allocation failed")?;
        let mut zeros = 0;
        for (i, &byte) in data.iter().enumerate() {
            if zeros == 2 {
                if byte == 3 {
                    if !matches!(data.get(i + 1), Some(0..=3)) {
                        return Err("invalid emulation prevention");
                    }
                    zeros = 0;
                    continue;
                }
                if byte < 3 {
                    return Err("unescaped SPS start code");
                }
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            bytes.push(byte);
        }
        Ok(Self { bytes, at: 0 })
    }

    fn take(&mut self, n: usize) -> Result<u32> {
        if n > 32 || self.at + n > self.bytes.len() * 8 {
            return Err("truncated SPS");
        }
        let mut value = 0;
        for _ in 0..n {
            value = (value << 1) | u32::from((self.bytes[self.at / 8] >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Ok(value)
    }

    fn ue(&mut self, max: u32) -> Result<u32> {
        let mut leading = 0;
        while self.take(1)? == 0 {
            leading += 1;
            if leading > 31 {
                return Err("oversized SPS code");
            }
        }
        let value = ((1u32 << leading) - 1) + self.take(leading)?;
        if value > max {
            return Err("SPS value out of range");
        }
        Ok(value)
    }

    // Consume a signed Exp-Golomb value without narrowing the negative range.
    fn signed(&mut self) -> Result<i64> {
        let code = i64::from(self.ue(u32::MAX)?);
        Ok(if code & 1 == 0 {
            -code / 2
        } else {
            (code + 1) / 2
        })
    }

    fn geometry(&mut self, id: u32, width: u32, height: u32, bit_depth: u32) -> Result<Sequence> {
        if width == 0 || height == 0 || (width | height) & 1 != 0 {
            return Err("invalid 4:2:0 extent");
        }
        let mut crop = [0; 4];
        if self.take(1)? != 0 {
            // Progressive 4:2:0 uses two luma samples per crop unit on both axes.
            for edge in &mut crop {
                *edge = 2 * self.ue(32767)?;
            }
        }
        let [left, right, top, bottom] = crop;
        if left + right >= width || top + bottom >= height {
            return Err("invalid SPS crop");
        }
        Ok(Sequence {
            id,
            coded_width: width,
            coded_height: height,
            left,
            top,
            width: width - left - right,
            height: height - top - bottom,
            bit_depth,
        })
    }
}

fn parse(profile: Profile, nal: &[u8]) -> Result<Sequence> {
    match profile {
        Profile::AvcHigh => {
            if nal.is_empty() || nal[0] & 0x9f != 7 || nal[0] & 0x60 == 0 {
                return Err("invalid AVC SPS header");
            }
            avc(Bits::rbsp(&nal[1..])?)
        }
        _ => {
            if !nal.starts_with(&[66, 1]) {
                return Err("invalid HEVC SPS header");
            }
            hevc(Bits::rbsp(&nal[2..])?, profile)
        }
    }
}

fn avc(mut b: Bits) -> Result<Sequence> {
    if b.take(8)? != 100 || b.take(8)? & 3 != 0 {
        return Err("wrong AVC profile");
    }
    b.take(8)?; // level_idc
    let id = b.ue(31)?;
    if b.ue(3)? != 1 || b.ue(6)? != 0 || b.ue(6)? != 0 {
        return Err("expected 8-bit AVC 4:2:0");
    }
    b.take(1)?; // qpprime_y_zero_transform_bypass_flag
    if b.take(1)? != 0 {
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
    b.ue(12)?; // log2_max_frame_num_minus4
    match b.ue(2)? {
        0 => {
            b.ue(12)?;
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
    b.ue(16)?; // max_num_ref_frames
    b.take(1)?; // gaps_in_frame_num_value_allowed_flag
    let width = (b.ue(4095)? + 1) * 16;
    let height = (b.ue(4095)? + 1) * 16;
    if b.take(1)? == 0 {
        return Err("interlaced AVC unsupported");
    }
    b.take(1)?; // direct_8x8_inference_flag
    b.geometry(id, width, height, 8)
}

fn hevc(mut b: Bits, profile: Profile) -> Result<Sequence> {
    b.take(4)?; // sps_video_parameter_set_id
    let layers = b.take(3)? as usize;
    let nested = b.take(1)?;
    if layers > 6 || (layers == 0 && nested == 0) {
        return Err("invalid HEVC sublayers");
    }
    let general = b.take(8)?;
    let ten = profile == Profile::HevcMain10;
    if general & 0xc0 != 0 || general & 31 != if ten { 2 } else { 1 } {
        return Err("wrong HEVC profile");
    }
    // profile_tier_level: compatibility flags, constraint flags and level.
    b.take(32)?;
    b.take(32)?;
    b.take(16)?;
    b.take(8)?;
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
    let id = b.ue(15)?;
    if b.ue(3)? != 1 {
        return Err("expected HEVC 4:2:0");
    }
    let width = b.ue(65535)?;
    let height = b.ue(65535)?;
    let depth = if ten { 10 } else { 8 };
    let seq = b.geometry(id, width, height, depth)?;
    if b.ue(8)? + 8 != depth || b.ue(8)? + 8 != depth {
        return Err("wrong HEVC bit depth");
    }
    Ok(seq)
}
