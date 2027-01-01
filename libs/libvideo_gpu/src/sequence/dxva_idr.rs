// SPDX-License-Identifier: MIT
//! Progressive AVC IDR import from the four short-mode D3D11 buffers.
use super::{avc_picture, AvcParameters, Bits, Profile, Result};
use crate::packet::Packet;
use ash::vk::native::StdVideoDecodeH264PictureInfo;

pub struct DxvaAvcIdr {
    pub parameters: AvcParameters,
    pub packet: Packet,
    pub picture: StdVideoDecodeH264PictureInfo,
}

impl DxvaAvcIdr {
    /// DXVA does not carry the full level or crop. Supply a dense StdVideo
    /// level and the visible size. Only right and bottom cropping is supported.
    /// The caller must bind the output surface named in the picture parameters.
    pub fn parse(
        parameters: &[u8],
        matrix: &[u8],
        bytes: &[u8],
        controls: &[u8],
        level_idc: u32,
        width: u32,
        height: u32,
        alignment: u64,
    ) -> Result<Self> {
        let parameters = parameters
            .try_into()
            .map_err(|_| "wrong DXVA AVC picture size")?;
        let matrix = matrix
            .try_into()
            .map_err(|_| "wrong DXVA AVC matrix size")?;
        let packet = Packet::from_dxva(Profile::AvcHigh, bytes, controls, alignment)?;
        let end = packet
            .offsets
            .get(1)
            .map_or(packet.payload_len, |&n| n as usize);
        let first = &packet.bytes[4..end];
        if first[0] & 31 != 5 {
            return Err("expected DXVA reference IDR");
        }
        let last = first.iter().rposition(|&b| b != 0).ok_or("empty IDR")?;
        let mut bits = Bits::prefix(&first[1..last + 1], 16)?;
        bits.ue(0)?;
        if !matches!(bits.ue(9)?, 2 | 7) {
            return Err("expected DXVA intra slice");
        }
        let pps_id = bits.ue(255)? as u8;
        let parameters =
            AvcParameters::from_dxva(parameters, matrix, pps_id, level_idc, width, height)?;
        let picture = parameters
            .with_records(|sps, pps| avc_picture::from_packet(&packet, sps, pps, true))?;
        Ok(Self {
            parameters,
            packet,
            picture,
        })
    }
}
