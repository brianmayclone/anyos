// SPDX-License-Identifier: MIT
//! Sequence geometry for progressive AVC High and single-layer HEVC 4:2:0.
//! Reads the SPS prefix only. This does not validate reference lists or VUI.
use super::{config::Config, Profile, Result};
use alloc::vec::Vec;

mod avc_chain;
pub(crate) use avc_chain::reference as avc_reference;
pub use avc_chain::{AvcChain, AvcFrame, DxvaAvcChain, DxvaAvcFrame};
mod avc_picture;
mod dxva_idr;
pub use dxva_idr::DxvaAvcIdr;
mod dxva_avc;
mod dxva_hevc;
pub use dxva_avc::DxvaAvcPicture;
mod avc_pps;
mod avc_sps;
mod avc_vui;
pub use avc_sps::AvcParameters;
mod hevc;
mod hevc_refs;
pub(crate) use hevc_refs::reference as hevc_reference;
pub use hevc_refs::HevcReferences;
mod hevc_order;
pub use hevc_order::HevcOrder;
mod hevc_stream;
pub use hevc_stream::{HevcAccessUnit, HevcStream};
mod hevc_picture;
mod hevc_pps;
mod hevc_vui;
pub use hevc::HevcParameters;
mod idr;
pub use idr::Idr;

#[cfg(test)]
pub(crate) mod tests;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Sequence {
    pub profile: Profile,
    pub min_block_size: u32,
    pub id: u32,
    pub vps_id: Option<u32>,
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
        Self::prefix(data, data.len())
    }

    // Stop after enough unescaped bytes to inspect a slice or PPS prefix.
    // Avoid copying the full compressed picture or cutting an escape in half.
    fn prefix(data: &[u8], limit: usize) -> Result<Self> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(data.len().min(limit))
            .map_err(|_| "RBSP allocation failed")?;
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
            if bytes.len() == limit {
                break;
            }
        }
        Ok(Self { bytes, at: 0 })
    }

    fn take(&mut self, n: usize) -> Result<u32> {
        if n > 32 || self.at + n > self.bytes.len() * 8 {
            return Err("truncated bit field");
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
                return Err("oversized Exp-Golomb code");
            }
        }
        let value = ((1u32 << leading) - 1) + self.take(leading)?;
        if value > max {
            return Err("bitstream value out of range");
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

    fn geometry(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        profile: Profile,
        cropped: bool,
    ) -> Result<Sequence> {
        if width == 0 || height == 0 || (width | height) & 1 != 0 {
            return Err("invalid 4:2:0 extent");
        }
        let mut crop = [0; 4];
        if cropped {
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
            vps_id: None,
            coded_width: width,
            coded_height: height,
            left,
            top,
            width: width - left - right,
            height: height - top - bottom,
            bit_depth: if profile == Profile::HevcMain10 {
                10
            } else {
                8
            },
            profile,
            min_block_size: 16,
        })
    }
}

fn parse(profile: Profile, nal: &[u8]) -> Result<Sequence> {
    match profile {
        Profile::AvcHigh => {
            if nal.is_empty() || nal[0] & 0x9f != 7 || nal[0] & 0x60 == 0 {
                return Err("invalid AVC SPS header");
            }
            avc_sps::prefix(&mut Bits::rbsp(&nal[1..])?).map(|(seq, _)| seq)
        }
        _ => {
            if !nal.starts_with(&[66, 1]) {
                return Err("invalid HEVC SPS header");
            }
            hevc::prefix(&mut Bits::rbsp(&nal[2..])?, profile).map(|p| p.sequence)
        }
    }
}

#[cfg(test)]
pub(crate) fn test_plans() -> [HevcReferences; 2] {
    let mut dpb = hevc_refs::Dpb::default();
    [20, 1].map(|kind| {
        let poc = i32::from(kind == 1);
        let mut bits = Bits {
            bytes: alloc::vec![0b00101110],
            at: 0,
        };
        let (next, mut plan) = dpb.plan(&mut bits, poc, kind, 2, false).unwrap();
        dpb = next;
        plan.command = Some(hevc_refs::Command {
            kind,
            profile: Profile::HevcMain,
            ids: [0, 5, 7],
            extent: ash::vk::Extent2D {
                width: 128,
                height: 96,
            },
            range: 256,
        });
        plan
    })
}
