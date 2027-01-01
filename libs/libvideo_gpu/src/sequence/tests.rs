// SPDX-License-Identifier: MIT
//! SPS prefixes only, ending at the last field inspected by parse().
use super::parse;
use crate::Profile::{self, AvcHigh, HevcMain, HevcMain10};
use alloc::vec::Vec;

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
    let mut b = Bits::default();
    b.put(100, 8); // High
    b.put(0, 8);
    b.put(31, 8);
    b.ue(3); // SPS id
    b.ue(chroma);
    b.ue(depth);
    b.ue(depth);
    b.put(0, 2); // transform bypass and scaling matrix absent
    b.ue(0); // log2_max_frame_num_minus4
    b.ue(0); // pic_order_cnt_type
    b.ue(0); // log2_max_pic_order_cnt_lsb_minus4
    b.ue(1); // max_num_ref_frames
    b.put(0, 1); // no gaps
    b.ue(7); // eight macroblocks across
    b.ue(5); // six rows
    b.put(3, 2); // frame_mbs_only_flag, direct_8x8_inference_flag
    b.crop(right);
    b.nal(&[0x67])
}

fn profile_tier(b: &mut Bits, idc: u32) {
    b.put(idc, 8); // profile space 0, main tier
    b.put(1 << (31 - idc), 32);
    b.put(0x90, 8); // progressive source, frame only
    b.put(0, 32);
    b.put(0, 8);
}

fn hevc(idc: u32, chroma: u32, depth: u32, width: u32, sublayers: bool) -> Vec<u8> {
    let mut b = Bits::default();
    b.put(0, 4); // VPS id
    b.put(if sublayers { 2 } else { 0 }, 3);
    b.put(1, 1); // temporal nesting
    profile_tier(&mut b, idc);
    b.put(93, 8);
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
    b.nal(&[0x42, 1])
}

fn check(profile: Profile, nal: &[u8], id: u32, depth: u32) {
    let s = parse(profile, nal).unwrap();
    assert_eq!((s.id, s.bit_depth), (id, depth));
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
