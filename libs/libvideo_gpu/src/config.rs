// SPDX-License-Identifier: MIT
//! MP4 decoder configuration record payloads, after container demux.
//! This validates record framing and classifies declared profiles only.
//! A decoder must parse the parameter sets before creating session parameters.
use super::{packet::Packet, Profile, Result};
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

const LIMIT: usize = 1 << 20;

#[derive(Debug)]
pub struct Config<'a> {
    pub profile: Profile,
    pub length_size: usize,
    /// Complete NAL units including the header, without length or start code.
    pub vps: Vec<&'a [u8]>,
    pub sps: Vec<&'a [u8]>,
    pub pps: Vec<&'a [u8]>,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (part, rest) = self
            .0
            .split_at_checked(n)
            .ok_or("truncated MP4 configuration")?;
        self.0 = rest;
        Ok(part)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn count(&mut self) -> Result<usize> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]) as usize)
    }

    fn nal(&mut self) -> Result<&'a [u8]> {
        let size = self.count()?;
        self.take(size)
    }
}

impl<'a> Config<'a> {
    fn new(profile: Profile, flags: u8) -> Result<Self> {
        let length_size = (flags & 3) as usize + 1;
        if length_size == 3 {
            return Err("reserved MP4 length width");
        }
        Ok(Self {
            profile,
            length_size,
            vps: Vec::new(),
            sps: Vec::new(),
            pps: Vec::new(),
        })
    }

    /// AVCDecoderConfigurationRecord with out-of-band High profile sets.
    pub fn avcc(data: &'a [u8]) -> Result<Self> {
        if data.len() > LIMIT {
            return Err("avcC too large");
        }
        let mut reader = Reader(data);
        let h = reader.take(6)?;
        if h[0] != 1 || h[1] != 100 || h[4] & 0xfc != 0xfc || h[5] & 0xe0 != 0xe0 {
            return Err("unsupported avcC header");
        }
        let mut config = Self::new(Profile::AvcHigh, h[4])?;
        for _ in 0..(h[5] & 31) {
            let nal = reader.nal()?;
            if nal.len() < 5 || nal[0] & 0x9f != 7 || nal[0] & 0x60 == 0 || nal[1] != 100 {
                return Err("invalid AVC sequence parameter set");
            }
            config.sps.push(nal);
        }
        for _ in 0..reader.byte()? {
            let nal = reader.nal()?;
            if nal.len() < 2 || nal[0] & 0x9f != 8 || nal[0] & 0x60 == 0 {
                return Err("invalid AVC picture parameter set");
            }
            config.pps.push(nal);
        }
        if config.sps.is_empty() || config.pps.is_empty() {
            return Err("missing AVC parameter sets");
        }
        // Older muxers omit the High profile extension. When present accept
        // only 4:2:0, eight bits per component and no SPS extensions.
        if !reader.0.is_empty() && reader.0 != [0xfd, 0xf8, 0xf8, 0] {
            return Err("unsupported avcC extension");
        }
        Ok(config)
    }

    /// HEVCDecoderConfigurationRecord for a single layer. Extra SEI arrays
    /// are checked for framing but do not become decoder parameter sets.
    pub fn hvcc(data: &'a [u8]) -> Result<Self> {
        if data.len() > LIMIT {
            return Err("hvcC too large");
        }
        let mut reader = Reader(data);
        let h = reader.take(23)?;
        if h[0] != 1
            || h[1] & 0xc0 != 0
            || h[13] & 0xf0 != 0xf0
            || h[15] & 0xfc != 0xfc
            || h[16] != 0xfd
        {
            return Err("unsupported hvcC header");
        }
        let profile = match (h[1] & 31, h[17], h[18]) {
            (1, 0xf8, 0xf8) => Profile::HevcMain,
            (2, 0xfa, 0xfa) => Profile::HevcMain10,
            _ => return Err("unsupported HEVC profile or bit depth"),
        };
        let mut config = Self::new(profile, h[21])?;
        let mut seen = 0u64;
        for _ in 0..h[22] {
            let tag = reader.byte()?;
            let kind = tag & 63;
            if tag & 0x40 != 0 || seen & (1u64 << kind) != 0 {
                return Err("invalid HEVC array");
            }
            seen |= 1u64 << kind;
            let count = reader.count()?;
            let max = match kind {
                32 | 33 => 16,
                34 => 64,
                39 | 40 => 256,
                _ => return Err("unsupported HEVC array"),
            };
            if count == 0 || count > max {
                return Err("invalid HEVC array count");
            }
            for _ in 0..count {
                let nal = reader.nal()?;
                if nal.len() < 3
                    || nal[0] != kind << 1
                    || !(1..=7).contains(&nal[1])
                    || (kind <= 34 && nal[1] != 1)
                {
                    return Err("invalid HEVC configuration NAL");
                }
                match kind {
                    32 => config.vps.push(nal),
                    33 => config.sps.push(nal),
                    34 => config.pps.push(nal),
                    _ => {}
                }
            }
        }
        if !reader.0.is_empty()
            || config.vps.is_empty()
            || config.sps.is_empty()
            || config.pps.is_empty()
        {
            return Err("incomplete or trailing hvcC data");
        }
        Ok(config)
    }

    pub fn packet(&self, sample: &[u8], alignment: u64) -> Result<Packet> {
        Packet::from_mp4(self.profile, sample, self.length_size, alignment)
    }
}
