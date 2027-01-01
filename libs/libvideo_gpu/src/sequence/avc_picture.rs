// SPDX-License-Identifier: MIT
//! Picture information for the first progressive, short-term AVC IDR.
//! Only parse the slice header. Entropy-coded macroblocks remain opaque.
use super::{AvcParameters, Bits, Idr, Profile, Result};
use ash::vk::native::{
    StdVideoDecodeH264PictureInfo as Picture, StdVideoDecodeH264PictureInfoFlags as Flags,
    StdVideoH264PictureParameterSet as Pps, StdVideoH264SequenceParameterSet as Sps,
};

impl Idr<'_> {
    /// Build a reference picture with zero frame number and both POCs zero.
    pub fn avc_picture(&self, pair: &AvcParameters) -> Result<Picture> {
        if self.sequence.profile != Profile::AvcHigh || self.sequence != pair.sequence {
            return Err("wrong AVC picture sequence");
        }
        pair.with_records(|sps, pps| {
            if self.sequence.id != u32::from(sps.seq_parameter_set_id)
                || pps.seq_parameter_set_id != sps.seq_parameter_set_id
                || self.pps_id != u32::from(pps.pic_parameter_set_id)
                || sps.flags.frame_mbs_only_flag() == 0
            {
                return Err("incompatible AVC picture parameters");
            }
            from_packet(&self.packet, sps, pps, false)
        })
    }
}

pub(super) fn from_packet(
    packet: &crate::packet::Packet,
    sps: &Sps,
    pps: &Pps,
    dxva: bool,
) -> Result<Picture> {
    if packet.offsets.first() != Some(&0)
        || packet.offsets.len() > 4096
        || packet.payload_len > packet.bytes.len()
    {
        return Err("invalid AVC picture range");
    }
    let mut last_mb = None;
    let mut identity = None;
    for (i, &offset) in packet.offsets.iter().enumerate() {
        let end = packet
            .offsets
            .get(i + 1)
            .map_or(packet.payload_len, |&n| n as usize);
        let nal = packet.bytes[..packet.payload_len]
            .get(offset as usize..end)
            .and_then(|bytes| bytes.strip_prefix(&[0, 0, 0, 1]))
            .ok_or("invalid AVC slice boundary")?;
        // DXVA includes trailing alignment zeros in the final slice.
        // Keep those in the upload but out of the RBSP prefix reader.
        let nal = if dxva && i + 1 == packet.offsets.len() {
            let last = nal.iter().rposition(|&b| b != 0).ok_or("empty AVC slice")?;
            &nal[..=last]
        } else {
            nal
        };
        let (mb, id, discard) = slice(nal, sps, pps)?;
        if last_mb.map_or(mb != 0, |prev| mb <= prev) {
            return Err("invalid AVC slice order");
        }
        last_mb = Some(mb);
        if identity
            .replace((id, discard))
            .is_some_and(|prev| prev != (id, discard))
        {
            return Err("inconsistent AVC picture headers");
        }
    }
    let (idr_pic_id, _) = identity.ok_or("empty AVC picture")?;
    let mut flags = Flags {
        _bitfield_align_1: [],
        _bitfield_1: Default::default(),
        __bindgen_padding_0: [0; 3],
    };
    flags.set_is_intra(1);
    flags.set_IdrPicFlag(1);
    flags.set_is_reference(1);
    Ok(Picture {
        flags,
        seq_parameter_set_id: sps.seq_parameter_set_id,
        pic_parameter_set_id: pps.pic_parameter_set_id,
        reserved1: 0,
        reserved2: 0,
        frame_num: 0,
        idr_pic_id,
        PicOrderCnt: [0, 0],
    })
}

fn slice(nal: &[u8], sps: &Sps, pps: &Pps) -> Result<(u32, u16, u32)> {
    let (&header, payload) = nal.split_first().ok_or("empty AVC slice")?;
    if header & 0x9f != 5 || header & 0x60 == 0 {
        return Err("expected reference AVC IDR");
    }
    // Even the largest supported address, frame and ID fields fit 32 bytes.
    let mut b = Bits::prefix(payload, 32)?;
    let blocks = (sps.pic_width_in_mbs_minus1 + 1) * (sps.pic_height_in_map_units_minus1 + 1);
    let mb = b.ue(blocks - 1)?;
    if !matches!(b.ue(9)?, 2 | 7) || b.ue(255)? != u32::from(pps.pic_parameter_set_id) {
        return Err("expected AVC intra slice with selected PPS");
    }
    if b.take(4 + usize::from(sps.log2_max_frame_num_minus4))? != 0 {
        return Err("nonzero AVC IDR frame number");
    }
    let id = b.ue(65535)? as u16;
    match sps.pic_order_cnt_type {
        0 => {
            if b.take(4 + usize::from(sps.log2_max_pic_order_cnt_lsb_minus4))? != 0
                || (pps.flags.bottom_field_pic_order_in_frame_present_flag() != 0
                    && b.signed()? != 0)
            {
                return Err("nonzero AVC IDR picture order count");
            }
        }
        2 => {} // Both counts are inferred as zero for an IDR.
        _ => return Err("unsupported AVC picture order mode"),
    }
    if pps.flags.redundant_pic_cnt_present_flag() != 0 && b.ue(127)? != 0 {
        return Err("redundant AVC slices unsupported");
    }
    let discard = b.take(1)?; // no_output_of_prior_pics_flag
    if b.take(1)? != 0 {
        return Err("long-term AVC IDR unsupported");
    }
    check_qp(&mut b, pps)?;
    Ok((mb, id, discard))
}

pub(super) fn check_qp(b: &mut Bits, pps: &Pps) -> Result<()> {
    let qp = 26 + i64::from(pps.pic_init_qp_minus26) + b.signed()?;
    if !(0..=51).contains(&qp) {
        return Err("invalid AVC slice QP");
    }
    if pps.flags.deblocking_filter_control_present_flag() != 0 && b.ue(2)? != 1 {
        for _ in 0..2 {
            if !(-6..=6).contains(&b.signed()?) {
                return Err("invalid AVC deblocking offset");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use alloc::vec::Vec;

    // x264 High 126x94 test clip. Only the parameter sets and IDR header
    // are needed. Slice payloads in the following tests are synthetic.
    const SPS: &[u8] = &[
        0x67, 0x64, 0, 0x0a, 0xac, 0xd9, 0x42, 0x0d, 0xea, 0xb0, 0x11, 0, 0, 3, 0, 1, 0, 0, 3, 0,
        0x0a, 0x0f, 0x12, 0x25, 0x96,
    ];
    const PPS: &[u8] = &[0x68, 0xeb, 0xe3, 0xcb, 0x22, 0xc0];
    const FIRST: &[u8] = &[0x65, 0x88, 0x84, 0, 0x9f];
    const SECOND: &[u8] = &[0x65, 0x42, 0x21, 0, 0xf0];

    fn idr(slices: &[&[u8]]) -> Idr<'static> {
        let config = Config {
            profile: Profile::AvcHigh,
            length_size: 1,
            vps: Vec::new(),
            sps: Vec::from([SPS]),
            pps: Vec::from([PPS]),
        };
        let mut bytes = Vec::new();
        for nal in slices {
            bytes.push(nal.len() as u8);
            bytes.extend_from_slice(nal);
        }
        config.idr(&bytes, 128).unwrap()
    }

    #[test]
    fn dxva_idr_packs_the_coded_frame_and_flat_scaling_lists() {
        let frame = idr(&[FIRST]);
        let dxva = frame.dxva_avc_picture(126, 0x1234_abcd).unwrap();
        let p: &[u8; 1040] = &dxva.parameters;
        // Eight by six macroblocks before cropping, surface 126 and four references.
        assert_eq!(&p[..6], &[7, 0, 5, 0, 126, 4]);
        // 4:2:0 reference, weighted P and implicit B prediction, consecutive
        // frame macroblocks, 8x8 transform and intra picture at level 1.0.
        assert_eq!(u16::from_le_bytes([p[6], p[7]]), 0xbd50);
        assert_eq!(&p[8..12], &[0, 0, 3, 0]);
        assert_eq!(&p[12..16], &[0xcd, 0xab, 0x34, 0x12]);
        assert_eq!(&p[16..32], &[0xff; 16]); // no prior surfaces
        assert!(p[32..168].iter().all(|&b| b == 0)); // all field order counts

        // QS, two chroma offsets, continuation, QP and L0/L1 defaults.
        assert_eq!(&p[168..175], &[0, 0xfe, 0xfe, 1, 0xfd, 2, 0]);
        assert!(p[176..216].iter().all(|&b| b == 0)); // no references, frame 0
        assert_eq!(&p[216..227], &[0, 0, 2, 0, 1, 1, 0, 0, 0, 1, 0]);
        assert!(p[228..].iter().all(|&b| b == 0)); // no slice groups
        assert_eq!(dxva.matrix, [16; 224]);
    }

    #[test]
    fn dxva_rejects_reserved_surfaces_zero_feedback_and_invalid_idr() {
        let mut frame = idr(&[FIRST]);
        assert!(frame.dxva_avc_picture(0, 1).is_ok());
        for index in [127, 128, 255] {
            assert!(frame.dxva_avc_picture(index, 1).is_err());
        }
        assert!(frame.dxva_avc_picture(0, 0).is_err());
        frame.packet.bytes[4] = 0x41; // replace IDR with non-IDR
        assert!(frame.dxva_avc_picture(0, 1).is_err());
        frame.packet.bytes[4] = FIRST[0];
        frame.packet.bytes[6] ^= 8; // nonzero IDR frame_num
        assert!(frame.dxva_avc_picture(0, 1).is_err());
    }

    #[test]
    fn x264_first_picture_and_additional_intra_slice() {
        let frame = idr(&[FIRST, SECOND]);
        let pair = frame.avc_parameters().unwrap();
        let p = frame.avc_picture(&pair).unwrap();
        assert_eq!(
            (
                p.flags.IdrPicFlag(),
                p.flags.is_intra(),
                p.flags.is_reference()
            ),
            (1, 1, 1)
        );
        assert_eq!((p.frame_num, p.idr_pic_id, p.PicOrderCnt), (0, 0, [0, 0]));
        assert_eq!((p.seq_parameter_set_id, p.pic_parameter_set_id), (0, 0));
        pair.with_records(|sps, pps| {
            let mut s = *sps;
            s.pic_order_cnt_type = 2;
            // POC type 2 omits the six-bit POC field. idr_pic_id = 1.
            assert_eq!(
                slice(&[0x65, 0x88, 0x82, 0x3c], &s, pps).unwrap(),
                (0, 1, 0)
            );
            s.pic_order_cnt_type = 1;
            assert!(slice(FIRST, &s, pps).is_err());
        });
    }

    #[test]
    fn rejects_nonzero_frame_and_poc_long_term_and_truncation() {
        let mut frame = idr(&[FIRST]);
        let pair = frame.avc_parameters().unwrap();
        for (index, mask) in [(0, 0x60), (2, 8), (3, 0x10), (3, 4)] {
            frame.packet.bytes[4 + index] ^= mask;
            assert!(frame.avc_picture(&pair).is_err());
            frame.packet.bytes[4 + index] ^= mask;
        }
        for end in 0..frame.packet.payload_len {
            frame.packet.payload_len = end;
            assert!(frame.avc_picture(&pair).is_err());
        }
    }

    #[test]
    fn slices_must_agree_on_picture_and_output_marking() {
        let mut frame = idr(&[FIRST, SECOND]);
        let pair = frame.avc_parameters().unwrap();
        let offset = frame.packet.offsets[1] as usize;
        frame.packet.bytes[offset + 7] |= 2; // no_output_of_prior_pics_flag
        assert!(frame.avc_picture(&pair).is_err());
        let other_id = idr(&[FIRST, &[0x65, 0x42, 0x20, 0x80, 0x3c]]);
        assert!(other_id.avc_picture(&pair).is_err());
        let mut wrong = idr(&[FIRST]);
        wrong.pps_id = 1;
        assert!(wrong.avc_picture(&pair).is_err());
    }
}
