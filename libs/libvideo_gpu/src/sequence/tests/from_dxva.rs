// SPDX-License-Identifier: MIT
use super::{avc_bits, pair, sample, AvcHigh, Bits, Vec};
use crate::packet::DxvaPacket;
use crate::sequence::{DxvaAvcIdr, DxvaAvcPicture};

fn slice(mb: u32, pps: u32, poc: u32, long_term: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(mb);
    b.ue(2);
    b.ue(pps);
    b.put(0, 4); // frame_num
    b.ue(6); // idr_pic_id
    b.put(poc, 4);
    b.put(long_term, 2); // discard flag clear, long_term_reference_flag
    b.ue(0); // slice_qp_delta
    b.ue(1); // disable_deblocking_filter_idc
    b.put(1, 1);
    b.nal(&[0x65])
}

fn fixture(level: u8) -> (DxvaAvcPicture, DxvaPacket) {
    let mut b = avc_bits(3, 1, 0, 1);
    b.put(1, 2);
    let mut sps = b.nal(&[0x67]);
    sps[3] = level;
    let picture = pair(&sps).unwrap().dxva_template(1, 7).unwrap();
    let input = sample(&[&slice(0, 11, 0, 0)]);
    (picture, DxvaPacket::from_mp4(AvcHigh, &input, 4).unwrap())
}

fn import(
    p: &DxvaAvcPicture,
    d: &DxvaPacket,
    level: u32,
    w: u32,
    h: u32,
) -> crate::Result<DxvaAvcIdr> {
    DxvaAvcIdr::parse(
        &p.parameters,
        &p.matrix,
        &d.bytes,
        &d.controls,
        level,
        w,
        h,
        96,
    )
}

#[test]
fn restores_cropped_idr_at_level_boundary() {
    for (wire, level) in [(30, 7), (31, 8)] {
        let (p, d) = fixture(wire);
        let idr = import(&p, &d, level, 126, 94).unwrap();
        let seq = idr.parameters.sequence;
        assert_eq!((seq.coded_width, seq.coded_height), (128, 96));
        assert_eq!((seq.width, seq.height), (126, 94));
        idr.parameters.with_records(|sps, pps| {
            assert_eq!(sps.level_idc, level);
            assert_eq!(sps.seq_parameter_set_id, pps.seq_parameter_set_id);
            assert_eq!(sps.seq_parameter_set_id, idr.picture.seq_parameter_set_id);
            assert_eq!(pps.pic_parameter_set_id, 11);
            assert_eq!(pps.pic_init_qp_minus26, -3);
            assert_eq!(pps.chroma_qp_index_offset, -2);
            assert_eq!(pps.flags.transform_8x8_mode_flag(), 1);
        });
        assert_eq!(idr.picture.pic_parameter_set_id, 11);
        assert_eq!(idr.picture.idr_pic_id, 6);
        assert_eq!(idr.picture.flags.IdrPicFlag(), 1);
        assert_eq!(idr.picture.flags.is_reference(), 1);
        assert_eq!(idr.picture.PicOrderCnt, [0, 0]);
        assert_eq!(idr.packet.offsets, [0]);
        assert_eq!(idr.packet.payload_len, 129);
        assert_eq!(idr.packet.bytes.len(), 192);
        assert_eq!(&idr.packet.bytes[..5], &[0, 0, 0, 1, 0x65]);
        assert!(import(&p, &d, 15 - level, 126, 94).is_err());
    }
}

#[test]
fn rejects_bad_geometry_level_and_picture_state() {
    let (p, d) = fixture(31);
    for (w, h) in [(0, 94), (125, 94), (126, 95), (130, 94), (126, 98)] {
        assert!(import(&p, &d, 8, w, h).is_err());
    }
    assert!(import(&p, &d, u32::MAX, 126, 94).is_err());
    for (offset, mask) in [(6, 64), (7, 16), (7, 128), (16, 1), (32, 1), (214, 1)] {
        let mut bad = p.clone();
        bad.parameters[offset] ^= mask;
        assert!(import(&bad, &d, 8, 126, 94).is_err(), "offset {offset}");
    }
    let mut bad = p.clone();
    bad.matrix[223] = 17;
    assert!(import(&bad, &d, 8, 126, 94).is_err());
}

#[test]
fn rejects_truncated_buffers_and_zero_alignment() {
    let (p, d) = fixture(31);
    for (params, matrix, controls, alignment) in [
        (1039, 224, 10, 96),
        (1040, 223, 10, 96),
        (1040, 224, 9, 96),
        (1040, 224, 10, 0),
    ] {
        assert!(DxvaAvcIdr::parse(
            &p.parameters[..params],
            &p.matrix[..matrix],
            &d.bytes,
            &d.controls[..controls],
            8,
            126,
            94,
            alignment
        )
        .is_err());
    }
}

#[test]
fn checks_each_slice_against_first_pps_and_short_term_idr() {
    let (p, _) = fixture(31);
    let first = slice(0, 11, 0, 0);
    for (pps, poc, long_term, ok) in [
        (11, 0, 0, true),
        (12, 0, 0, false),
        (11, 1, 0, false),
        (11, 0, 1, false),
    ] {
        let second = slice(8, pps, poc, long_term);
        let input = sample(&[&first, &second]);
        let d = DxvaPacket::from_mp4(AvcHigh, &input, 4).unwrap();
        assert_eq!(import(&p, &d, 8, 126, 94).is_ok(), ok);
    }
}

#[test]
fn checks_macroblock_and_dpb_limits_before_import() {
    let (mut p, d) = fixture(30);
    // 48 macroblocks fit level 1.0, with at most eight retained pictures.
    p.parameters[5] = 8;
    assert!(import(&p, &d, 0, 126, 94).is_ok());
    p.parameters[5] = 9;
    assert!(import(&p, &d, 0, 126, 94).is_err());
    p.parameters[5] = 1;
    p.parameters[..4].fill(0xff);
    assert!(import(&p, &d, 7, 1 << 20, 1 << 20).is_err());
}

#[test]
fn minimum_level_uses_bipred_flag_and_dpb_without_claiming_the_stream_rate() {
    let (mut p, _) = fixture(30);
    p.parameters[5] = 8;
    assert_eq!(DxvaAvcIdr::minimum_level(&p.parameters), Some(0));
    p.parameters[5] = 9;
    assert_eq!(DxvaAvcIdr::minimum_level(&p.parameters), Some(1));
    p.parameters[7] |= 0x40;
    assert_eq!(DxvaAvcIdr::minimum_level(&p.parameters), Some(8));
    p.parameters[..4].fill(0xff);
    assert_eq!(DxvaAvcIdr::minimum_level(&p.parameters), None);
}
