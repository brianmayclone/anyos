// SPDX-License-Identifier: MIT
//! Synthetic parameter-set and slice prefixes, not decodable pictures.
use super::parse;
use crate::config::Config;
use crate::Profile::{self, AvcHigh, HevcMain, HevcMain10};
use alloc::{vec, vec::Vec};

#[derive(Default)]
struct Bits(Vec<u8>);

impl Bits {
    fn put(&mut self, value: u32, width: u32) {
        for shift in (0..width).rev() {
            self.0.push(((value >> shift) & 1) as u8);
        }
    }

    fn ue(&mut self, n: u32) {
        let width = 32 - (n + 1).leading_zeros();
        self.put(0, width - 1);
        self.put(n + 1, width);
    }

    // Pack MSB first, zero-pad the last byte, then escape the RBSP payload.
    fn nal(self, header: &[u8]) -> Vec<u8> {
        let mut out = header.to_vec();
        let mut zeros = 0;
        for chunk in self.0.chunks(8) {
            let byte = chunk
                .iter()
                .enumerate()
                .fold(0u8, |v, (i, &b)| v | (b << (7 - i)));
            if zeros == 2 && byte <= 3 {
                out.push(3);
                zeros = 0;
            }
            out.push(byte);
            zeros = if byte == 0 { zeros + 1 } else { 0 };
        }
        out
    }

    fn crop(&mut self, right: u32) {
        self.put(1, 1);
        for offset in [0, right, 0, 1] {
            self.ue(offset);
        }
    }
}

fn avc(chroma: u32, depth: u32, right: u32) -> Vec<u8> {
    avc_with_id(3, chroma, depth, right)
}

fn avc_with_id(id: u32, chroma: u32, depth: u32, right: u32) -> Vec<u8> {
    avc_bits(id, chroma, depth, right).nal(&[0x67])
}

fn avc_bits(id: u32, chroma: u32, depth: u32, right: u32) -> Bits {
    let mut b = Bits::default();
    b.put(100, 8); // High
    b.put(0, 8);
    b.put(31, 8);
    b.ue(id); // SPS id
    b.ue(chroma);
    b.ue(depth);
    b.ue(depth);
    b.put(0, 2); // transform bypass and scaling matrix absent
    b.ue(0); // log2_max_frame_num_minus4
    b.ue(0); // pic_order_cnt_type
    b.ue(0); // log2_max_pic_order_cnt_lsb_minus4
    b.ue(4); // max_num_ref_frames
    b.put(0, 1); // no gaps
    b.ue(7); // eight macroblocks across
    b.ue(5); // six rows
    b.put(3, 2); // frame_mbs_only_flag, direct_8x8_inference_flag
    b.crop(right);
    b
}

fn profile_tier(b: &mut Bits, idc: u32) {
    b.put(idc, 8); // profile space 0, main tier
    b.put(1 << (31 - idc), 32);
    b.put(0x90, 8); // progressive source, frame only
    b.put(0, 32);
    b.put(0, 8);
}

fn hevc_prefix(idc: u32, chroma: u32, depth: u32, width: u32, sublayers: bool) -> Bits {
    hevc_prefix_level(idc, chroma, depth, width, sublayers, 93)
}

fn hevc_prefix_level(
    idc: u32,
    chroma: u32,
    depth: u32,
    width: u32,
    sublayers: bool,
    level: u32,
) -> Bits {
    let mut b = Bits::default();
    b.put(0, 4); // VPS id
    b.put(if sublayers { 2 } else { 0 }, 3);
    b.put(1, 1); // temporal nesting
    profile_tier(&mut b, idc);
    b.put(level, 8);
    if sublayers {
        b.put(0b1001, 4); // profile only in layer 0, level only in layer 1
        b.put(0, 12); // six reserved pairs
        profile_tier(&mut b, idc);
        b.put(90, 8);
    }
    b.ue(5); // SPS id
    b.ue(chroma);
    b.ue(width);
    b.ue(96);
    b.crop(1);
    b.ue(depth);
    b.ue(depth);
    b.ue(4); // log2_max_pic_order_cnt_lsb_minus4
    b
}

fn hevc_blocks(mut b: Bits, ordering: &[(u32, u32)], min_minus3: u32, diff: u32) -> Vec<u8> {
    b.put((ordering.len() > 1) as u32, 1); // sub_layer_ordering_info_present_flag
    for &(buffer_minus1, reorder) in ordering {
        b.ue(buffer_minus1);
        b.ue(reorder);
        b.ue(0); // max_latency_increase_plus1
    }
    b.ue(min_minus3);
    b.ue(diff);
    b.nal(&[0x42, 1])
}

fn hevc(idc: u32, chroma: u32, depth: u32, width: u32, sublayers: bool) -> Vec<u8> {
    let b = hevc_prefix(idc, chroma, depth, width, sublayers);
    let ordering = [(1, 0), (2, 1), (3, 2)];
    hevc_blocks(b, if sublayers { &ordering } else { &ordering[2..] }, 0, 3)
}

#[test]
fn hevc_coded_size_uses_minimum_block_not_ctb_or_visible_size() {
    let make = |width, min_minus3, diff| {
        hevc_blocks(
            hevc_prefix(1, 1, 0, width, false),
            &[(2, 1)],
            min_minus3,
            diff,
        )
    };
    let seq = parse(HevcMain, &make(112, 1, 2)).unwrap();
    assert_eq!((seq.min_block_size, seq.width), (16, 110));
    for nal in [
        make(126, 0, 3), // width not divisible by eight
        make(120, 1, 2), // width divisible by eight but not sixteen
        make(128, 0, 0), // CTB below 16
        make(128, 1, 3), // CTB above 64
    ] {
        assert!(parse(HevcMain, &nal).is_err());
    }
}

#[test]
fn hevc_sublayer_ordering_can_be_inferred_but_must_be_consistent() {
    let make =
        |ordering: &[(u32, u32)]| hevc_blocks(hevc_prefix(1, 1, 0, 128, true), ordering, 0, 3);
    assert!(parse(HevcMain, &make(&[(3, 2)])).is_ok());
    for ordering in [
        [(1, 0), (1, 2), (3, 2)], // reorder exceeds buffer minus one
        [(2, 0), (1, 1), (3, 2)], // buffer decreases
        [(1, 1), (2, 0), (3, 2)], // reorder decreases
    ] {
        assert!(parse(HevcMain, &make(&ordering)).is_err(), "{ordering:?}");
    }
}

fn check(profile: Profile, nal: &[u8], id: u32, depth: u32) {
    let s = parse(profile, nal).unwrap();
    assert_eq!((s.id, s.bit_depth), (id, depth));
    assert_eq!(s.min_block_size, if profile == AvcHigh { 16 } else { 8 });
    assert_eq!((s.coded_width, s.coded_height), (128, 96));
    assert_eq!((s.width, s.height), (126, 94));
    for n in 0..nal.len() {
        assert!(
            parse(profile, &nal[..n]).is_err(),
            "{profile:?} accepted {n} bytes"
        );
    }
}

#[test]
fn avc_progressive_crop_and_truncation() {
    check(AvcHigh, &avc(1, 0, 1), 3, 8);
}

#[test]
fn hevc_crop_sublayers_and_truncation() {
    for sublayers in [false, true] {
        check(HevcMain, &hevc(1, 1, 0, 128, sublayers), 5, 8);
        check(HevcMain10, &hevc(2, 1, 2, 128, sublayers), 5, 10);
    }
}

#[test]
fn rejects_unsupported_profiles_depths_and_chroma() {
    let mut baseline = avc(1, 0, 1);
    baseline[1] = 66;
    for nal in [baseline, avc(1, 2, 1), avc(2, 0, 1)] {
        assert!(parse(AvcHigh, &nal).is_err());
    }
    for nal in [
        hevc(2, 1, 0, 128, false),
        hevc(1, 1, 2, 128, false),
        hevc(1, 2, 0, 128, false),
    ] {
        assert!(parse(HevcMain, &nal).is_err());
    }
}

#[test]
fn rejects_empty_and_overcropped_pictures() {
    for right in [64, 65] {
        assert!(parse(AvcHigh, &avc(1, 0, right)).is_err());
    }
    for width in [0, 1, 2] {
        assert!(parse(HevcMain, &hevc(1, 1, 0, width, false)).is_err());
    }
}

#[test]
fn rejects_invalid_emulation_prevention() {
    let mut nal = hevc(1, 1, 0, 128, false);
    let at = nal.windows(3).position(|w| w == [0, 0, 3]).unwrap();
    // An escape can only precede bytes 0..=3. Corrupt the profile
    // bytes while keeping all later field positions unchanged.
    nal[at + 3] = 4;
    assert!(parse(HevcMain, &nal).is_err());
    assert!(parse(HevcMain, &nal[..at + 3]).is_err());
}

#[test]
fn avc_scaling_list_and_signed_poc_offsets_before_crop() {
    let mut b = Bits::default();
    b.put(100, 8);
    b.put(31, 16);
    for value in [0, 1, 0, 0] {
        b.ue(value);
    }
    b.put(0b011, 3); // bypass off, scaling matrix and first list present
    b.ue(16); // delta_scale -8 selects the default list
    b.put(0, 7); // remaining lists absent
    b.ue(0);
    b.ue(1); // pic_order_cnt_type
    b.put(0, 1);
    for value in [2, 1, 2, 3, 4] {
        b.ue(value);
    } // signed offsets and two-entry cycle
    b.ue(2);
    b.put(0, 1);
    b.ue(7);
    b.ue(5);
    b.put(7, 3); // progressive, direct inference, crop
    for value in [1, 2, 3, 4] {
        b.ue(value);
    }
    let seq = parse(AvcHigh, &b.nal(&[0x67])).unwrap();
    assert_eq!((seq.left, seq.top, seq.width, seq.height), (2, 6, 122, 82));
}

fn picture_set(profile: Profile, id: u32, sequence: u32) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.ue(id);
    bits.ue(sequence);
    bits.nal(if profile == AvcHigh {
        &[0x68]
    } else {
        &[0x44, 1]
    })
}

fn avc_slice(first_mb: u32, slice_type: u32, pps: u32) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.ue(first_mb);
    bits.ue(slice_type);
    bits.ue(pps);
    bits.nal(&[0x65])
}

fn hevc_slice(kind: u8, first: bool, pps: u32) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.put(first as u32, 1);
    bits.put(1, 1); // no_output_of_prior_pics_flag
    bits.ue(pps);
    bits.nal(&[kind << 1, 1])
}

fn sample(nals: &[&[u8]]) -> Vec<u8> {
    let mut sample = Vec::new();
    for nal in nals {
        sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        sample.extend_from_slice(nal);
    }
    sample
}

#[test]
fn avc_idr_selects_sets_by_id_and_preserves_a_large_slice() {
    let other_sps = avc_with_id(1, 2, 0, 0); // unused 4:2:2 sequence
    let sps = avc(1, 0, 1);
    let other_pps = picture_set(AvcHigh, 0, 1);
    let pps = picture_set(AvcHigh, 11, 3);
    let config = Config {
        profile: AvcHigh,
        length_size: 4,
        vps: vec![],
        sps: vec![&other_sps, &sps],
        pps: vec![&other_pps, &pps],
    };
    for kind in [2, 7] {
        let mut first = avc_slice(0, kind, 11);
        first.resize(70_000, 0x55);
        let second = avc_slice(24, kind, 11);
        let data = sample(&[&first, &second]);
        let idr = config.idr(&data, 96).unwrap();
        assert_eq!(
            (idr.pps_id, idr.sequence.id, idr.sequence.width),
            (11, 3, 126)
        );
        assert_eq!(idr.pps, pps.as_slice());
        assert_eq!(idr.sps, sps.as_slice());
        assert_eq!((idr.vps_id, idr.vps), (None, None));
        assert_eq!(idr.packet.offsets.as_slice(), [0, 70_004]);
        assert_eq!(idr.packet.payload_len, data.len());
        assert_eq!(idr.packet.bytes.len(), data.len().next_multiple_of(96));
        assert_eq!(&idr.packet.bytes[4..70_004], first.as_slice());
    }
}

#[test]
fn hevc_idr_selects_vps_and_both_idr_types() {
    for profile in [HevcMain, HevcMain10] {
        let mut sps = if profile == HevcMain {
            hevc(1, 1, 0, 128, false)
        } else {
            hevc(2, 1, 2, 128, true)
        };
        sps[2] |= 6 << 4; // sps_video_parameter_set_id
        let vps = [0x40, 1, 0x6c];
        let other_pps = picture_set(profile, 0, 5);
        let pps = picture_set(profile, 9, 5);
        let mut config = Config {
            profile,
            length_size: 4,
            vps: vec![&[0x40, 1, 0x0c], &vps],
            sps: vec![&sps],
            pps: vec![&other_pps, &pps],
        };
        for kind in [19, 20] {
            let data = sample(&[&hevc_slice(kind, true, 9), &hevc_slice(kind, false, 9)]);
            let idr = config.idr(&data, 128).unwrap();
            assert_eq!((idr.pps_id, idr.sequence.id, idr.vps_id), (9, 5, Some(6)));
            assert_eq!(idr.vps, Some(vps.as_slice()));
            assert_eq!(idr.pps, pps.as_slice());
            assert_eq!(idr.sps, sps.as_slice());
            assert_eq!(idr.packet.offsets.len(), 2);
            config.vps.push(&vps);
            assert!(config.idr(&data, 128).is_err());
            config.vps.pop();
            config.vps.pop();
            assert!(config.idr(&data, 128).is_err());
            config.vps.push(&vps);
        }
    }
}

#[test]
fn idr_rejects_missing_and_ambiguous_pps_and_sps() {
    let sps = avc(1, 0, 1);
    let other = avc_with_id(1, 1, 0, 0);
    let pps = picture_set(AvcHigh, 4, 3);
    let other_pps = picture_set(AvcHigh, 2, 1);
    let data = sample(&[&avc_slice(0, 2, 4)]);
    let mut config = Config {
        profile: AvcHigh,
        length_size: 4,
        vps: vec![],
        sps: vec![&other, &sps],
        pps: vec![&other_pps],
    };
    assert!(config.idr(&data, 1).is_err()); // no PPS 4
    config.pps.push(&pps);
    assert!(config.idr(&data, 1).is_ok());
    config.pps.push(&pps);
    assert!(config.idr(&data, 1).is_err());
    config.pps.pop();
    config.sps.pop();
    assert!(config.idr(&data, 1).is_err()); // no SPS 3
    config.sps.extend([sps.as_slice(), sps.as_slice()]);
    assert!(config.idr(&data, 1).is_err());
}

#[test]
fn avc_idr_rejects_bad_headers_non_idr_and_mixed_slices() {
    let sps = avc(1, 0, 1);
    let a = picture_set(AvcHigh, 1, 3);
    let b = picture_set(AvcHigh, 2, 3);
    let config = Config {
        profile: AvcHigh,
        length_size: 4,
        vps: vec![],
        sps: vec![&sps],
        pps: vec![&a, &b],
    };
    let first = avc_slice(0, 2, 1);
    let mut non_idr = first.clone();
    non_idr[0] = 0x61;
    for data in [
        sample(&[&[0x65, 0]]),
        sample(&[&non_idr]),
        sample(&[&avc_slice(0, 0, 1)]),
        sample(&[&avc_slice(1, 2, 1)]),
        sample(&[&first, &first]),
        sample(&[&first, &avc_slice(8, 2, 2)]),
        sample(&[&first, &avc_slice(48, 2, 1)]),
        sample(&[&first, &avc_slice(9, 2, 1), &avc_slice(8, 2, 1)]),
        sample(&[&first, &avc_slice(8, 1, 1)]),
    ] {
        assert!(config.idr(&data, 1).is_err(), "{data:?}");
    }
}

#[test]
fn hevc_idr_rejects_bad_headers_non_idr_and_mixed_slices() {
    let sps = hevc(1, 1, 0, 128, false);
    let a = picture_set(HevcMain, 1, 5);
    let b = picture_set(HevcMain, 2, 5);
    let config = Config {
        profile: HevcMain,
        length_size: 4,
        vps: vec![&[0x40, 1, 0x0c]],
        sps: vec![&sps],
        pps: vec![&a, &b],
    };
    let first = hevc_slice(19, true, 1);
    for data in [
        sample(&[&[0x26, 1, 0x80]]),
        sample(&[&hevc_slice(21, true, 1)]),
        sample(&[&hevc_slice(19, false, 1)]),
        sample(&[&first, &first]),
        sample(&[&first, &hevc_slice(19, false, 2)]),
        sample(&[&first, &hevc_slice(21, false, 1)]),
        sample(&[&first, &hevc_slice(20, false, 1)]),
    ] {
        assert!(config.idr(&data, 1).is_err(), "{data:?}");
    }
}

#[test]
fn avc_reserved_constraint_bits_do_not_change_geometry() {
    let mut nal = avc(1, 0, 1);
    let original = parse(AvcHigh, &nal).unwrap();
    nal[2] |= 3;
    assert_eq!(parse(AvcHigh, &nal).unwrap(), original);
}

mod avc_picture_parameters {
    use super::{Bits, Vec};
    use crate::sequence::avc_pps::parse;

    fn signed(bits: &mut Bits, value: i32) {
        bits.ue(value.unsigned_abs() * 2 - u32::from(value > 0));
    }

    pub(super) fn fields(qp: i32, qs: i32, chroma: i32, groups_minus_one: u32) -> Bits {
        with_bipred(qp, qs, chroma, groups_minus_one, 2)
    }

    fn with_bipred(qp: i32, qs: i32, chroma: i32, groups_minus_one: u32, mode: u32) -> Bits {
        let mut b = Bits::default();
        b.ue(11); // pic_parameter_set_id
        b.ue(3); // seq_parameter_set_id
        b.put(0b10, 2); // CABAC, no bottom-field POC
        b.ue(groups_minus_one);
        if groups_minus_one == 1 {
            b.ue(0); // interleaved slice groups
            b.ue(0);
            b.ue(0);
        }
        b.ue(2);
        b.ue(1);
        b.put(1, 1); // weighted_pred_flag
        b.put(mode, 2); // weighted_bipred_idc
        signed(&mut b, qp);
        signed(&mut b, qs);
        signed(&mut b, chroma);
        b.put(0b110, 3); // deblocking control, constrained intra, no redundant pictures
        b
    }

    pub(super) fn finish(mut b: Bits, extension: Option<i32>) -> Vec<u8> {
        if let Some(second) = extension {
            b.put(0b10, 2); // 8x8 transform enabled, no scaling matrix
            signed(&mut b, second);
        }
        b.put(1, 1); // rbsp_stop_one_bit, padded by nal()
        b.nal(&[0x68])
    }

    #[test]
    fn converts_base_and_extended_pps_to_stdvideo() {
        for extension in [None, Some(5)] {
            let nal = finish(fields(-4, 3, -2, 0), extension);
            let p = parse(&nal, 11, 3).unwrap();
            assert_eq!((p.pic_parameter_set_id, p.seq_parameter_set_id), (11, 3));
            assert_eq!(p.num_ref_idx_l0_default_active_minus1, 2);
            assert_eq!(p.num_ref_idx_l1_default_active_minus1, 1);
            assert_eq!(p.weighted_bipred_idc, 2);
            assert_eq!((p.pic_init_qp_minus26, p.pic_init_qs_minus26), (-4, 3));
            assert_eq!(p.chroma_qp_index_offset, -2);
            assert_eq!(
                p.second_chroma_qp_index_offset,
                extension.unwrap_or(-2) as i8
            );
            assert_eq!(p.flags.entropy_coding_mode_flag(), 1);
            assert_eq!(p.flags.bottom_field_pic_order_in_frame_present_flag(), 0);
            assert_eq!(p.flags.weighted_pred_flag(), 1);
            assert_eq!(p.flags.deblocking_filter_control_present_flag(), 1);
            assert_eq!(p.flags.constrained_intra_pred_flag(), 1);
            assert_eq!(p.flags.redundant_pic_cnt_present_flag(), 0);
            assert_eq!(
                p.flags.transform_8x8_mode_flag(),
                u32::from(extension.is_some())
            );
            assert_eq!(p.flags.pic_scaling_matrix_present_flag(), 0);
            assert!(p.pScalingLists.is_null());
        }
    }

    #[test]
    fn signed_values_must_fit_the_eight_bit_profile() {
        for (low, high, chroma) in [(-26, 25, -12), (25, -26, 12)] {
            let nal = finish(fields(low, high, chroma, 0), Some(-chroma));
            assert!(parse(&nal, 11, 3).is_ok());
        }
        for n in [-27, 26] {
            for b in [fields(n, 0, 0, 0), fields(0, n, 0, 0)] {
                assert!(parse(&finish(b, None), 11, 3).is_err());
            }
        }
        for n in [-13, 13] {
            assert!(parse(&finish(fields(0, 0, n, 0), None), 11, 3).is_err());
            assert!(parse(&finish(fields(0, 0, 0, 0), Some(n)), 11, 3).is_err());
        }
    }

    #[test]
    fn rejects_wrong_ids_wrong_header_and_bad_trailing_bits() {
        let mut nal = finish(fields(1, 0, 0, 0), Some(1));
        assert!(parse(&nal, 12, 3).is_err());
        assert!(parse(&nal, 11, 4).is_err());
        for len in 0..nal.len() {
            assert!(parse(&nal[..len], 11, 3).is_err());
        }
        nal[0] = 0x67;
        assert!(parse(&nal, 11, 3).is_err());
        nal[0] = 0x68;
        nal.push(0);
        assert!(parse(&nal, 11, 3).is_err());
        *nal.last_mut().unwrap() = 0x80; // extra stop bit after extension
        assert!(parse(&nal, 11, 3).is_err());
        let missing_stop = fields(0, 0, 0, 0).nal(&[0x68]);
        assert!(parse(&missing_stop, 11, 3).is_err());
    }

    #[test]
    fn rejects_reserved_bipred_mode() {
        let nal = finish(with_bipred(0, 0, 0, 0, 3), None);
        assert!(parse(&nal, 11, 3).is_err());
    }

    #[test]
    fn rejects_slice_groups_and_explicit_scaling_lists() {
        assert!(parse(&finish(fields(0, 0, 0, 1), None), 11, 3).is_err());
        let mut b = fields(0, 0, 0, 0);
        b.put(0b111, 3); // 8x8, scaling matrix, first list present
        signed(&mut b, -8); // use default list
        b.put(0, 7); // remaining lists absent
        signed(&mut b, 0);
        assert!(parse(&finish(b, None), 11, 3).is_err());
    }
}

fn pair(sps: &[u8]) -> super::Result<super::AvcParameters> {
    use avc_picture_parameters::{fields, finish};
    let pps = finish(fields(-3, 0, -2, 0), Some(-2));
    let config = Config {
        profile: AvcHigh,
        length_size: 4,
        vps: vec![],
        sps: vec![sps],
        pps: vec![&pps],
    };
    config
        .idr(&sample(&[&avc_slice(0, 2, 11)]), 96)?
        .avc_parameters()
}

pub(crate) fn avc_parameters() -> super::AvcParameters {
    let mut b = avc_bits(3, 1, 0, 1);
    b.put(1, 2); // no VUI, RBSP stop
    let mut nal = b.nal(&[0x67]);
    nal[3] = 10; // model advertises level 1.0
    pair(&nal).unwrap()
}

#[test]
fn avc_pair_checks_level_and_sps_end() {
    let mut b = avc_bits(3, 1, 0, 1);
    b.put(1, 2);
    let mut nal = b.nal(&[0x67]);
    pair(&nal).unwrap().with_records(|sps, pps| {
        assert_eq!(sps.level_idc, 8);
        assert_eq!(sps.seq_parameter_set_id, pps.seq_parameter_set_id);
        assert!(sps.pSequenceParameterSetVui.is_null());
    });
    nal[3] = 99;
    assert!(pair(&nal).is_err());
    nal[3] = 31;
    nal.push(0);
    assert!(pair(&nal).is_err());
}

#[test]
fn avc_pair_binds_vui_after_move() {
    let mut b = avc_bits(3, 1, 0, 1);
    b.put(1, 1); // VUI
    b.put(0, 4); // aspect, overscan, signal, chroma location
    b.put(1, 1); // timing
    b.put(1, 32);
    b.put(10, 32);
    b.put(0, 5); // fixed rate, HRD x2, pic_struct, restrictions
    b.put(1, 1);
    let params = pair(&b.nal(&[0x67])).unwrap();
    let moved = alloc::boxed::Box::new(params);
    let vui = moved.vui().unwrap();
    assert_eq!(vui.time_scale, 10);
    moved.with_records(|sps, _| {
        assert_eq!(sps.flags.vui_parameters_present_flag(), 1);
        assert!(core::ptr::eq(sps.pSequenceParameterSetVui, vui));
    });
}

fn hevc_ordering(b: &mut Bits) {
    b.put(0, 1); // one sublayer
    b.ue(3); // four DPB slots
    b.ue(2); // reorder
    b.ue(0); // no latency limit
}

fn hevc_sets(profile: Profile) -> [Vec<u8>; 3] {
    let (idc, depth) = match profile {
        HevcMain => (1, 0),
        HevcMain10 => (2, 2),
        AvcHigh => panic!("expected HEVC"),
    };
    let mut v = Bits::default();
    v.put(0, 4); // VPS 0
    v.put(3, 2); // base layer internal and available
    v.put(0, 9); // one layer, one sublayer
    v.put(1, 1); // temporal nesting
    v.put(0xffff, 16);
    profile_tier(&mut v, idc);
    v.put(30, 8); // level 1.0
    hevc_ordering(&mut v);
    v.put(0, 6);
    v.ue(0); // no further layer sets
    v.put(1, 3); // no timing, no extension, stop

    let mut s = hevc_prefix_level(idc, 1, depth, 128, false, 30);
    hevc_ordering(&mut s);
    for value in [0, 3, 0, 3, 0, 0] {
        s.ue(value); // coding blocks 8..64, transforms 4..32, hierarchy depths
    }
    s.put(0b0110, 4); // AMP and SAO, no scaling lists or PCM
    s.ue(0); // no short-term reference sets
    s.put(0b001001, 6); // no long-term refs or MVP, smoothing, no VUI/extensions, stop

    let mut p = Bits::default();
    p.ue(9); // PPS
    p.ue(5); // SPS
    p.put(0, 7); // independent slices, no extra header bits, sign hiding or CABAC init
    p.ue(0);
    p.ue(0); // default L0 and L1 counts
    p.ue(0); // signed initial QP delta
    p.put(0, 3); // no constrained intra, transform skip or CU QP delta
    p.ue(0);
    p.ue(0); // signed chroma offsets
    p.put(0, 10); // no optional prediction, tiles, filters, scaling or list modification
    p.ue(0); // log2_parallel_merge_level_minus2
    p.put(1, 3); // no extensions, stop
    [v.nal(&[0x40, 1]), s.nal(&[0x42, 1]), p.nal(&[0x44, 1])]
}

fn hevc_records(profile: Profile, sets: &[Vec<u8>; 3]) -> super::Result<super::HevcParameters> {
    let config = Config {
        profile,
        length_size: 4,
        vps: vec![&sets[0]],
        sps: vec![&sets[1]],
        pps: vec![&sets[2]],
    };
    config
        .idr(&sample(&[&hevc_slice(19, true, 9)]), 128)?
        .hevc_parameters()
}

pub(crate) fn hevc_parameters(profile: Profile) -> super::HevcParameters {
    hevc_records(profile, &hevc_sets(profile)).unwrap()
}

#[test]
fn hevc_records_require_complete_parameter_sets_and_final_stop_bits() {
    for profile in [HevcMain, HevcMain10] {
        let sets = hevc_sets(profile);
        let params = hevc_records(profile, &sets).unwrap();
        assert_eq!(
            (params.sequence().width, params.sequence().height),
            (126, 94)
        );
        assert_eq!(params.dpb().max_dec_pic_buffering_minus1[0], 3);
        assert!(params.vui().is_none());
        for index in 0..3 {
            let mut bad = sets.clone();
            bad[index].push(0);
            assert!(hevc_records(profile, &bad).is_err());
            bad[index].pop();
            while bad[index].pop().is_some() {
                assert!(
                    hevc_records(profile, &bad).is_err(),
                    "set {index}, {} bytes",
                    bad[index].len()
                );
            }
        }
    }
}

#[test]
fn hevc_records_reject_unlinked_vps_and_incompatible_profile_or_tier() {
    let mut sets = hevc_sets(HevcMain);
    sets[0][2] |= 1 << 4; // VPS 1, SPS still points to VPS 0
    assert!(hevc_records(HevcMain, &sets).is_err());
    sets[0] = hevc_sets(HevcMain10)[0].clone();
    assert!(hevc_records(HevcMain, &sets).is_err());
    sets = hevc_sets(HevcMain);
    sets[0][6] |= 1 << 5; // VPS high tier, SPS main tier
    assert!(hevc_records(HevcMain, &sets).is_err());
}
mod from_dxva;
