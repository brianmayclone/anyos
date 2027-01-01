// SPDX-License-Identifier: MIT
//! Resolve references for one IDR access unit. Slice and PPS parsing stops
//! after the identifying fields; this is not a full syntax validator.
use super::{Bits, Config, Profile, Result, Sequence};
use crate::packet::Packet;

#[derive(Debug)]
pub struct Idr<'a> {
    pub packet: Packet,
    pub sequence: Sequence,
    pub pps_id: u32,
    pub vps_id: Option<u32>,
    pub pps: &'a [u8],
    pub sps: &'a [u8],
    pub vps: Option<&'a [u8]>,
}

impl<'a> Config<'a> {
    /// Select parameter sets by identifier, independent of array order.
    /// No state from an earlier access unit is needed for this lookup.
    pub fn idr(&self, sample: &[u8], alignment: u64) -> Result<Idr<'a>> {
        let packet = self.packet(sample, alignment)?;
        let avc = self.profile == Profile::AvcHigh;
        let mut selected = None;
        let mut last_mb = 0;
        for (i, &offset) in packet.offsets.iter().enumerate() {
            let end = packet
                .offsets
                .get(i + 1)
                .map_or(packet.payload_len, |&v| v as usize);
            // Packet generated these boundaries and a four-byte prefix.
            let nal = &packet.bytes[offset as usize + 4..end];
            let (pps, kind) = if avc {
                if nal[0] & 31 != 5 {
                    return Err("expected AVC IDR");
                }
                let mut b = Bits::prefix(&nal[1..], 16)?;
                let mb = b.ue(4096 * 4096 - 1)?;
                if (i == 0 && mb != 0) || (i != 0 && mb <= last_mb) {
                    return Err("unsupported AVC slice order");
                }
                last_mb = mb;
                if !matches!(b.ue(9)?, 2 | 7) {
                    return Err("expected AVC intra slice");
                }
                (b.ue(255)?, 5)
            } else {
                let kind = nal[0] >> 1;
                if !matches!(kind, 19 | 20) {
                    return Err("expected HEVC IDR");
                }
                let mut b = Bits::prefix(&nal[2..], 4)?;
                if (b.take(1)? != 0) != (i == 0) {
                    return Err("invalid HEVC first segment flag");
                }
                b.take(1)?; // no_output_of_prior_pics_flag
                (b.ue(63)?, kind)
            };
            if selected
                .replace((pps, kind))
                .is_some_and(|prev| prev != (pps, kind))
            {
                return Err("inconsistent IDR slices");
            }
        }
        let (pps_id, _) = selected.ok_or("no IDR slices")?;
        let mut picture = None;
        for &nal in &self.pps {
            let bytes = if avc {
                if nal.is_empty() || nal[0] & 0x9f != 8 || nal[0] & 0x60 == 0 {
                    return Err("invalid AVC PPS");
                }
                &nal[1..]
            } else {
                nal.strip_prefix(&[68, 1]).ok_or("invalid HEVC PPS")?
            };
            let mut b = Bits::prefix(bytes, 4)?;
            let id = b.ue(if avc { 255 } else { 63 })?;
            let sps_id = b.ue(if avc { 31 } else { 15 })?;
            if id == pps_id && picture.replace((nal, sps_id)).is_some() {
                return Err("ambiguous PPS");
            }
        }
        let (pps, sps_id) = picture.ok_or("missing referenced PPS")?;
        let mut sequence = None;
        for (index, &nal) in self.sps.iter().enumerate() {
            // Check geometry and format only for the selected sequence.
            let id = if avc {
                if nal.is_empty() || nal[0] & 0x9f != 7 || nal[0] & 0x60 == 0 {
                    return Err("invalid AVC SPS header");
                }
                let mut bits = Bits::prefix(&nal[1..], 5)?;
                bits.take(24)?;
                bits.ue(31)?
            } else {
                let payload = nal
                    .strip_prefix(&[66, 1])
                    .ok_or("invalid HEVC SPS header")?;
                // Up to six optional sublayer profile/level pairs.
                super::hevc::header(&mut Bits::prefix(payload, 96)?)?.2
            };
            if id == sps_id && sequence.replace((nal, index)).is_some() {
                return Err("ambiguous SPS");
            }
        }
        let (sps, index) = sequence.ok_or("missing referenced SPS")?;
        let sequence = self.sequence(index)?;
        if avc && last_mb >= (sequence.coded_width / 16) * (sequence.coded_height / 16) {
            return Err("slice outside AVC picture");
        }
        let vps_id = sequence.vps_id;
        let mut vps = None;
        if let Some(id) = vps_id {
            for &nal in &self.vps {
                let payload = nal.strip_prefix(&[64, 1]).ok_or("invalid HEVC VPS")?;
                let candidate = payload.first().ok_or("empty HEVC VPS")? >> 4;
                if u32::from(candidate) == id && vps.replace(nal).is_some() {
                    return Err("ambiguous VPS");
                }
            }
            if vps.is_none() {
                return Err("missing referenced VPS");
            }
        }
        Ok(Idr {
            packet,
            sequence,
            pps_id,
            vps_id,
            pps,
            sps,
            vps,
        })
    }
}
