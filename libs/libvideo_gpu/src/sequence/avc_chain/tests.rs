// SPDX-License-Identifier: MIT
//! Synthetic slice headers only. No entropy-coded macroblocks.
use super::parse_p;
use ash::vk::native::{
    StdVideoH264PictureParameterSet as Pps, StdVideoH264SequenceParameterSet as Sps,
};

fn parameters() -> (Sps, Pps) {
    // StdVideo records contain integers, bitfields and optional raw pointers.
    let mut s: Sps = unsafe { core::mem::zeroed() };
    let mut p: Pps = unsafe { core::mem::zeroed() };
    s.flags.set_frame_mbs_only_flag(1);
    s.pic_order_cnt_type = 2;
    s.max_num_ref_frames = 1;
    s.pic_width_in_mbs_minus1 = 7;
    s.pic_height_in_map_units_minus1 = 5;
    p.pic_parameter_set_id = 3;
    (s, p)
}

// first_mb=0, P, PPS=3, frame_num=9, default L0, no list change,
// no adaptive marking, QP delta=0. Bits: 1 1 00100 1001 0 0 0 1.
const P: &[u8] = &[0x41, 0xc9, 0x22];

#[test]
fn accepts_both_p_types_and_all_nonzero_reference_priorities() {
    let (mut s, p) = parameters();
    for header in [0x21, 0x41, 0x61] {
        assert_eq!(parse_p(&[header, 0xc9, 0x22], &s, &p), Ok(9));
        // slice_type=5 signals that all slices are P.
        assert_eq!(parse_p(&[header, 0x98, 0x92, 0x20], &s, &p), Ok(9));
    }
    s.log2_max_frame_num_minus4 = 12;
    assert_eq!(parse_p(&[0x41, 0xc9, 0x4b, 0x86, 0x20], &s, &p), Ok(0xa5c3));
}

#[test]
fn requires_one_active_l0_reference() {
    let (s, mut p) = parameters();
    let one = &[0x41, 0xc9, 0x39]; // override=1, active_minus1=ue(0)
    let two = &[0x41, 0xc9, 0x34, 0x40]; // override=1, active_minus1=ue(1)
    assert_eq!(parse_p(one, &s, &p), Ok(9));
    assert!(parse_p(two, &s, &p).is_err());
    p.num_ref_idx_l0_default_active_minus1 = 1;
    assert!(parse_p(P, &s, &p).is_err());
    assert_eq!(parse_p(one, &s, &p), Ok(9));
}

#[test]
fn rejects_forbidden_nonreference_and_wrong_nal_or_slice_type() {
    let (s, p) = parameters();
    for header in [0xc1, 0x01, 0x40, 0x42, 0x45, 0x47] {
        assert!(parse_p(&[header, 0xc9, 0x22], &s, &p).is_err());
    }
    for payload in [
        [0x52, 0x48, 0x80], // first_mb=1
        [0xcb, 0x22, 0],    // PPS=4
        [0xa2, 0x48, 0x80], // B
        [0xb2, 0x48, 0x80], // I
        [0x90, 0x92, 0x20], // SP
        [0x94, 0x92, 0x20], // SI
        [0x8b, 0x24, 0x88], // invalid slice_type=10
        [0xc9, 0x2a, 0],    // ref_pic_list_modification_flag_l0
        [0xc9, 0x26, 0],    // adaptive_ref_pic_marking_mode_flag
    ] {
        let [a, b, c] = payload;
        assert!(parse_p(&[0x41, a, b, c], &s, &p).is_err(), "{payload:x?}");
    }
}

#[test]
fn unsupported_sequence_and_picture_controls_are_rejected() {
    let (s, p) = parameters();
    for mode in [0, 1] {
        let mut bad = s;
        bad.pic_order_cnt_type = mode;
        assert!(parse_p(P, &bad, &p).is_err());
    }
    for refs in [0, 2] {
        let mut bad = s;
        bad.max_num_ref_frames = refs;
        assert!(parse_p(P, &bad, &p).is_err());
    }
    let mut unrelated = p;
    unrelated.seq_parameter_set_id = 1;
    assert!(parse_p(P, &s, &unrelated).is_err());
    let mut wide = s;
    wide.log2_max_frame_num_minus4 = 13;
    assert!(parse_p(&[0x41, 0xc9, 0x4b, 0x86, 0x10], &wide, &p).is_err());
    let mut field = s;
    field.flags.set_frame_mbs_only_flag(0);
    assert!(parse_p(P, &field, &p).is_err());
    let mut weighted = p;
    weighted.flags.set_weighted_pred_flag(1);
    assert!(parse_p(P, &s, &weighted).is_err());
    let mut redundant = p;
    redundant.flags.set_redundant_pic_cnt_present_flag(1);
    assert!(parse_p(P, &s, &redundant).is_err());
}

#[test]
fn rejects_truncated_headers_and_out_of_range_qp_or_cabac() {
    let (s, mut p) = parameters();
    let all_p = &[0x41, 0x98, 0x92, 0x20];
    for end in 0..all_p.len() {
        assert!(parse_p(&all_p[..end], &s, &p).is_err());
    }
    assert!(parse_p(&[0x41, 0xc9, 0x20], &s, &p).is_err()); // missing QP
    assert_eq!(parse_p(&[0x41, 0xc9, 0x20, 0x19, 0], &s, &p), Ok(9)); // QP 51
                                                                      // se(+26) and se(-27) would give QP 52 and -1.
    assert!(parse_p(&[0x41, 0xc9, 0x20, 0x1a, 0], &s, &p).is_err());
    assert!(parse_p(&[0x41, 0xc9, 0x20, 0x1b, 0x80], &s, &p).is_err());
    p.flags.set_entropy_coding_mode_flag(1);
    assert_eq!(parse_p(&[0x41, 0xc9, 0x23], &s, &p), Ok(9)); // CABAC 0, QP delta 0
    assert!(parse_p(&[0x41, 0xc9, 0x20, 0x90], &s, &p).is_err()); // CABAC 3
    assert!(parse_p(P, &s, &p).is_err()); // CABAC 0 without QP delta
}

#[test]
fn rejects_missing_or_aliased_coding_slots_before_recording() {
    use super::{reference, AvcFrame, Picture};
    use crate::{packet::Packet, Profile};
    use ash::vk::{self, Handle};

    // StdVideo picture contains only integers and flags.
    let mut picture: Picture = unsafe { core::mem::zeroed() };
    picture.flags.set_is_reference(1);
    let mut frame = AvcFrame {
        sequence: crate::sequence::Sequence {
            profile: Profile::AvcHigh,
            min_block_size: 16,
            id: 0,
            vps_id: None,
            coded_width: 128,
            coded_height: 96,
            left: 0,
            top: 0,
            width: 128,
            height: 96,
            bit_depth: 8,
        },
        modulus: 16,
        packet: Packet::from_mp4(Profile::AvcHigh, &[3, 0x41, 0xc9, 0x22], 1, 96).unwrap(),
        picture,
        setup: 1,
        previous: Some((0, reference(&picture))),
    };
    let check = |frame: &AvcFrame, layers| {
        frame.with_coding_scope(
            vk::VideoSessionKHR::from_raw(1),
            vk::VideoSessionParametersKHR::from_raw(2),
            vk::Buffer::from_raw(3),
            vk::ImageView::from_raw(4),
            vk::ImageView::from_raw(4),
            layers,
            |begin, info| {
                (
                    begin.reference_slot_count,
                    info.reference_slot_count,
                    info.dst_picture_resource.base_array_layer,
                )
            },
        )
    };
    assert_eq!(check(&frame, 2), Ok((2, 1, 1)));
    assert!(check(&frame, 1).is_err());
    frame.setup = 0;
    assert!(check(&frame, 2).is_err());
    frame.previous = None;
    assert!(check(&frame, 2).is_err());
    frame.picture.flags.set_IdrPicFlag(1);
    assert_eq!(check(&frame, 2), Ok((1, 0, 0)));
    frame.packet.offsets.push(4);
    assert!(check(&frame, 2).is_err());
}
