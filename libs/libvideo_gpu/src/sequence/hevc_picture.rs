// SPDX-License-Identifier: MIT
//! First reference IDR in a single-layer progressive HEVC stream.
//! Inspect independent slice headers only, without decoding coding units.
use super::{Bits, HevcParameters, Idr, Profile, Result};
use ash::vk::native::{
    StdVideoDecodeH265PictureInfo as Picture, StdVideoDecodeH265PictureInfoFlags as Flags,
    StdVideoH265PictureParameterSet as Pps, StdVideoH265SequenceParameterSet as Sps,
};

impl Idr<'_> {
    /// Build a picture with POC zero and no entries in the three reference sets.
    pub fn hevc_picture(&self, triple: &HevcParameters) -> Result<Picture> {
        if self.sequence.profile == Profile::AvcHigh || self.sequence != triple.sequence() {
            return Err("wrong HEVC picture sequence");
        }
        triple.with_records(|vps, sps, pps| {
            let vps_id = vps.vps_video_parameter_set_id;
            let sps_id = sps.sps_seq_parameter_set_id;
            if self.vps_id != Some(u32::from(vps_id))
                || self.sequence.vps_id != self.vps_id
                || sps.sps_video_parameter_set_id != vps_id
                || pps.sps_video_parameter_set_id != vps_id
                || self.sequence.id != u32::from(sps_id)
                || pps.pps_seq_parameter_set_id != sps_id
                || self.pps_id != u32::from(pps.pps_pic_parameter_set_id)
            {
                return Err("incompatible HEVC picture parameters");
            }
            if pps.flags.tiles_enabled_flag() != 0
                || pps.flags.slice_segment_header_extension_present_flag() != 0
            {
                return Err("HEVC tiles or slice extensions unsupported");
            }
            let ctb = ctb_size(sps);
            let count = sps.pic_width_in_luma_samples.div_ceil(ctb)
                * sps.pic_height_in_luma_samples.div_ceil(ctb);
            let packet = &self.packet;
            if pps.flags.entropy_coding_sync_enabled_flag() != 0 && packet.offsets.len() != 1 {
                return Err("HEVC wavefronts require one independent slice");
            }
            if packet.offsets.first() != Some(&0)
                || packet.offsets.len() > 4096
                || packet.offsets.len() > count as usize
                || packet.payload_len > packet.bytes.len()
            {
                return Err("invalid HEVC picture range");
            }
            let mut last = None;
            let mut identity = None;
            for (i, &offset) in packet.offsets.iter().enumerate() {
                let end = packet
                    .offsets
                    .get(i + 1)
                    .map_or(packet.payload_len, |&n| n as usize);
                let nal = packet.bytes[..packet.payload_len]
                    .get(offset as usize..end)
                    .and_then(|bytes| bytes.strip_prefix(&[0, 0, 0, 1]))
                    .ok_or("invalid HEVC slice boundary")?;
                let (address, discard) = slice(nal, i == 0, count, sps, pps)?;
                if last.is_some_and(|prev| address <= prev) {
                    return Err("invalid HEVC slice order");
                }
                last = Some(address);
                let key = (nal[0], discard);
                if identity.replace(key).is_some_and(|prev| prev != key) {
                    return Err("inconsistent HEVC IDR headers");
                }
            }
            let mut flags = Flags {
                _bitfield_align_1: [],
                _bitfield_1: Default::default(),
                __bindgen_padding_0: [0; 3],
            };
            flags.set_IrapPicFlag(1);
            flags.set_IdrPicFlag(1);
            flags.set_IsReference(1);
            Ok(Picture {
                flags,
                sps_video_parameter_set_id: vps_id,
                pps_seq_parameter_set_id: sps_id,
                pps_pic_parameter_set_id: pps.pps_pic_parameter_set_id,
                NumDeltaPocsOfRefRpsIdx: 0,
                PicOrderCntVal: 0,
                NumBitsForSTRefPicSetInSlice: 0,
                reserved: 0,
                RefPicSetStCurrBefore: [0xff; 8],
                RefPicSetStCurrAfter: [0xff; 8],
                RefPicSetLtCurr: [0xff; 8],
            })
        })
    }
}

// The SPS parser restricts coding tree blocks to 16, 32 or 64 pixels.
fn ctb_size(sps: &Sps) -> u32 {
    1u32 << (3
        + sps.log2_min_luma_coding_block_size_minus3
        + sps.log2_diff_max_min_luma_coding_block_size)
}

fn slice(nal: &[u8], first: bool, count: u32, sps: &Sps, pps: &Pps) -> Result<(u32, u32)> {
    // IDR_W_RADL or IDR_N_LP, forbidden bit clear, layer 0, temporal ID 0.
    let [38 | 40, 1, payload @ ..] = nal else {
        return Err("expected single-layer HEVC IDR");
    };
    // With no tiles and a single slice there is one substream per CTB row.
    // The device consumes the original escaped bytes including the offsets.
    let rows = if pps.flags.entropy_coding_sync_enabled_flag() != 0 {
        sps.pic_height_in_luma_samples.div_ceil(ctb_size(sps))
    } else {
        0
    };
    // At most 32 bits for each entry, plus bounded IDR header fields.
    let mut b = Bits::prefix(payload, 32 + 4 * rows as usize)?;
    if (b.take(1)? != 0) != first {
        return Err("invalid first HEVC segment flag");
    }
    let discard = b.take(1)?;
    if b.ue(63)? != u32::from(pps.pps_pic_parameter_set_id) {
        return Err("wrong HEVC slice PPS");
    }
    let address = if first {
        0
    } else {
        if pps.flags.dependent_slice_segments_enabled_flag() != 0 && b.take(1)? != 0 {
            return Err("dependent HEVC slice unsupported");
        }
        let width = u32::BITS - (count - 1).leading_zeros();
        let addr = b.take(width as usize)?;
        if addr == 0 || addr >= count {
            return Err("HEVC segment address outside picture");
        }
        addr
    };
    if b.take(usize::from(pps.num_extra_slice_header_bits))? != 0 || b.ue(2)? != 2 {
        return Err("expected HEVC intra slice");
    }
    if pps.flags.output_flag_present_flag() != 0 && b.take(1)? == 0 {
        return Err("non-output HEVC picture unsupported");
    }
    // IDRs omit the POC and reference-set syntax. Both profiles are 4:2:0.
    let sao = sps.flags.sample_adaptive_offset_enabled_flag() != 0 && b.take(2)? != 0;
    let qp = 26 + i64::from(pps.init_qp_minus26) + b.signed()?;
    if !(-6 * i64::from(sps.bit_depth_luma_minus8)..=51).contains(&qp) {
        return Err("invalid HEVC slice QP");
    }
    if pps.flags.pps_slice_chroma_qp_offsets_present_flag() != 0 {
        for base in [pps.pps_cb_qp_offset, pps.pps_cr_qp_offset] {
            let delta = b.signed()?;
            if !(-12..=12).contains(&delta) || !(-12..=12).contains(&(delta + i64::from(base))) {
                return Err("invalid HEVC chroma QP offset");
            }
        }
    }
    let mut disabled = pps.flags.pps_deblocking_filter_disabled_flag() != 0;
    if pps.flags.deblocking_filter_override_enabled_flag() != 0 && b.take(1)? != 0 {
        disabled = b.take(1)? != 0;
        if !disabled {
            for _ in 0..2 {
                if !(-6..=6).contains(&b.signed()?) {
                    return Err("invalid HEVC deblocking offset");
                }
            }
        }
    }
    if pps.flags.pps_loop_filter_across_slices_enabled_flag() != 0 && (sao || !disabled) {
        b.take(1)?;
    }
    let mut entry_bytes = 0u64;
    if rows != 0 {
        let entries = b.ue(rows - 1)?;
        if entries != rows - 1 {
            return Err("wrong HEVC wavefront entry count");
        }
        if entries != 0 {
            let width = b.ue(31)? as usize + 1;
            for _ in 0..entries {
                entry_bytes += u64::from(b.take(width)?) + 1;
            }
        }
    }
    let alignment = 8 - b.at % 8;
    if b.take(alignment)? != 1 << (alignment - 1) || b.at >= b.bytes.len() * 8 {
        return Err("invalid HEVC alignment or missing slice data");
    }
    if rows != 0 {
        // Offsets count emulation-prevention bytes, while b.at counts RBSP
        // bits. Map the aligned header back to its original byte length.
        let header = escaped_length(payload, b.at / 8)?;
        if entry_bytes >= (payload.len() - header) as u64 {
            return Err("HEVC wavefront entry outside slice data");
        }
    }
    Ok((address, discard))
}

// Bits::prefix already validated the escape syntax up to the header end.
fn escaped_length(data: &[u8], rbsp_len: usize) -> Result<usize> {
    let mut zeros = 0;
    let mut seen = 0;
    for (index, &byte) in data.iter().enumerate() {
        if zeros == 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        seen += 1;
        if seen == rbsp_len {
            return Ok(index + 1);
        }
    }
    Err("truncated HEVC wavefront header")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{packet::Packet, sequence::tests::hevc_parameters};
    use alloc::vec::Vec;

    // 128x96, four 64x64 CTBs. PPS 9, SAO off, zero QP delta.
    const FIRST: &[u8] = &[38, 1, 0x85, 0x33, 0x80];
    const NEXT: &[u8] = &[38, 1, 0x05, 0x2c, 0xc0, 0x80];

    fn frame(params: &HevcParameters, nals: &[&[u8]]) -> Idr<'static> {
        let sequence = params.sequence();
        let mut sample = Vec::new();
        for nal in nals {
            sample.push(nal.len() as u8);
            sample.extend_from_slice(nal);
        }
        Idr {
            packet: Packet::from_mp4(sequence.profile, &sample, 1, 128).unwrap(),
            sequence,
            pps_id: 9,
            vps_id: Some(0),
            pps: &[],
            sps: &[],
            vps: None,
        }
    }

    #[test]
    fn dxva_idr_packs_main_and_main10_without_reference_surfaces() {
        for (profile, format) in [(Profile::HevcMain, 0x0801), (Profile::HevcMain10, 0x0891)] {
            let params = hevc_parameters(profile);
            let idr = frame(&params, &[FIRST, NEXT]);
            let p: [u8; 232] = params.dxva_idr(&idr, 126, 0x1234_abcd).unwrap();
            // The coded 128x96 contains 16x12 minimum coding blocks before cropping.
            assert_eq!(&p[..4], &[16, 0, 12, 0]);
            assert_eq!(u16::from_le_bytes([p[4], p[5]]), format);
            assert_eq!(&p[6..12], &[126, 3, 0, 3, 0, 3]);
            assert_eq!(&p[12..24], &[0; 12]);

            // AMP, SAO and strong smoothing, then IRAP, IDR and intra flags.
            assert_eq!(&p[24..32], &[6, 0, 8, 0, 0, 0, 7, 0]);
            assert_eq!(&p[32..124], &[0; 92]); // no tiles, current POC zero
            assert_eq!(&p[124..139], &[0xff; 15]); // invalid reference surfaces
            assert_eq!(&p[139..200], &[0; 61]); // reserved byte and 15 POCs
            assert_eq!(&p[200..224], &[0xff; 24]); // before, after and long-term
            assert_eq!(&p[224..228], &[0; 4]);
            assert_eq!(&p[228..], &[0xcd, 0xab, 0x34, 0x12]);
        }
    }

    #[test]
    fn dxva_idr_requires_a_valid_surface_feedback_and_consistent_slices() {
        for profile in [Profile::HevcMain, Profile::HevcMain10] {
            let params = hevc_parameters(profile);
            let mut idr = frame(&params, &[FIRST, NEXT]);
            assert!(params.dxva_idr(&idr, 0, 1).is_ok());
            for index in [127, 128, 255] {
                assert!(params.dxva_idr(&idr, index, 1).is_err());
            }
            assert!(params.dxva_idr(&idr, 0, 0).is_err());
            let second = idr.packet.offsets[1] as usize + 4;
            idr.packet.bytes[second] = 40; // mixed IDR types
            assert!(params.dxva_idr(&idr, 0, 1).is_err());
            idr.packet.bytes[4] = 40;
            assert!(params.dxva_idr(&idr, 0, 1).is_ok());
            idr.pps_id = 8;
            assert!(params.dxva_idr(&idr, 0, 1).is_err());
        }
    }

    #[test]
    fn both_profiles_and_idr_types_have_empty_reference_sets() {
        for profile in [Profile::HevcMain, Profile::HevcMain10] {
            let params = hevc_parameters(profile);
            let mut idr = frame(&params, &[FIRST, NEXT]);
            for kind in [38, 40] {
                for &offset in &idr.packet.offsets {
                    idr.packet.bytes[offset as usize + 4] = kind;
                }
                let p = idr.hevc_picture(&params).unwrap();
                assert_eq!(
                    (
                        p.flags.IrapPicFlag(),
                        p.flags.IdrPicFlag(),
                        p.flags.IsReference()
                    ),
                    (1, 1, 1)
                );
                assert_eq!(
                    (
                        p.sps_video_parameter_set_id,
                        p.pps_seq_parameter_set_id,
                        p.pps_pic_parameter_set_id
                    ),
                    (0, 5, 9)
                );
                assert_eq!(p.PicOrderCntVal, 0);
                assert_eq!(p.RefPicSetStCurrBefore, [0xff; 8]);
                assert_eq!(p.RefPicSetStCurrAfter, [0xff; 8]);
                assert_eq!(p.RefPicSetLtCurr, [0xff; 8]);
            }
        }
    }

    #[test]
    fn rejects_bad_nal_ids_addresses_and_boundaries() {
        let params = hevc_parameters(Profile::HevcMain);
        for (index, value) in [
            (0, 40),
            (0, 39),
            (1, 2),
            (1, 9),
            (2, 0x85),
            (2, 0x45),
            (2, 0x06),
            (3, 0x0c),
            (3, 0x28),
            (4, 0xc1),
        ] {
            let mut idr = frame(&params, &[FIRST, NEXT]);
            let at = idr.packet.offsets[1] as usize + 4;
            idr.packet.bytes[at + index] = value;
            assert!(idr.hevc_picture(&params).is_err(), "{index} {value}");
        }
        let mut idr = frame(&params, &[FIRST, NEXT, NEXT]);
        assert!(idr.hevc_picture(&params).is_err());
        idr.packet.offsets[1] = u32::MAX;
        assert!(idr.hevc_picture(&params).is_err());
        let mut idr = frame(&params, &[FIRST]);
        for end in 0..idr.packet.payload_len {
            idr.packet.payload_len = end;
            assert!(idr.hevc_picture(&params).is_err());
        }
    }

    #[test]
    fn wavefront_entries_leave_data_in_the_last_row() {
        for profile in [Profile::HevcMain, Profile::HevcMain10] {
            hevc_parameters(profile).with_records(|_, sps, pps| {
                let mut p = *pps;
                p.flags.set_entropy_coding_sync_enabled_flag(1);
                // One entry, one bit, first substream one byte long.
                let mut nal = [38, 1, 0x85, 0x32, 0xa8, 0xff, 0x80];
                assert_eq!(slice(&nal, true, 4, sps, &p).unwrap(), (0, 0));
                for end in 0..nal.len() {
                    assert!(slice(&nal[..end], true, 4, sps, &p).is_err());
                }
                nal[4] = 0xb8; // two-byte first substream, no final row left
                assert_eq!(
                    slice(&nal, true, 4, sps, &p).unwrap_err(),
                    "HEVC wavefront entry outside slice data"
                );
                assert!(slice(FIRST, true, 4, sps, &p).is_err());
            });
        }
        assert_eq!(escaped_length(&[0, 0, 3, 0, 0, 3, 1, 0xff], 5), Ok(7));
    }

    #[test]
    fn x265_header_with_sao_and_loop_filter() {
        let params = hevc_parameters(Profile::HevcMain10);
        params.with_records(|_, sps, pps| {
            let mut p = *pps;
            p.pps_pic_parameter_set_id = 0;
            p.flags.set_pps_loop_filter_across_slices_enabled_flag(1);
            let header = [40, 1, 0xaf, 0x26, 0xb6];
            assert_eq!(slice(&header, true, 4, sps, &p).unwrap(), (0, 0));
            p.pps_pic_parameter_set_id = 9;
            p.flags.set_dependent_slice_segments_enabled_flag(1);
            let mut dependent = NEXT.to_vec();
            dependent[3] |= 0x40;
            assert!(slice(&dependent, false, 4, sps, &p).is_err());
        });
    }
}
