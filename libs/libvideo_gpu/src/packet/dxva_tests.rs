// SPDX-License-Identifier: MIT
use super::{DxvaPacket, Profile::*};
use alloc::vec;

#[test]
fn avc_skips_metadata_and_charges_padding_to_last_slice_only() {
    // AUD, IDR with an emulation prevention byte, SEI, another IDR slice, filler.
    let sample = [
        2, 9, 0x10, 5, 0x65, 0, 0, 3, 1, 2, 6, 0x80, 2, 0x65, 0x55, 2, 12, 0x80,
    ];
    let p = DxvaPacket::from_mp4(AvcHigh, &sample, 1).unwrap();
    let mut expected = vec![0, 0, 1, 0x65, 0, 0, 3, 1, 0, 0, 1, 0x65, 0x55];
    expected.resize(128, 0);
    assert_eq!(p.bytes, expected);
    assert_eq!(
        p.controls,
        [0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 8, 0, 0, 0, 120, 0, 0, 0, 0, 0,]
    );
}

#[test]
fn hevc_big_endian_sample_lengths_become_packed_little_endian_controls() {
    for profile in [HevcMain, HevcMain10] {
        for width in [2, 4] {
            let mut sample = vec![];
            for (kind, len) in [(39, 3u32), (19, 256), (19, 3), (40, 3)] {
                sample.extend_from_slice(&len.to_be_bytes()[4 - width..]);
                sample.extend_from_slice(&[kind << 1, 1]);
                sample.resize(sample.len() + len as usize - 2, 0x82);
            }
            let p = DxvaPacket::from_mp4(profile, &sample, width).unwrap();
            let mut expected = vec![0, 0, 1, 38, 1];
            expected.resize(259, 0x82);
            expected.extend_from_slice(&[0, 0, 1, 38, 1, 0x82]);
            expected.resize(384, 0);
            assert_eq!(p.bytes, expected);
            // 259 = 0x103 in both the first length and second location.
            assert_eq!(
                p.controls,
                [0, 0, 0, 0, 3, 1, 0, 0, 0, 0, 3, 1, 0, 0, 125, 0, 0, 0, 0, 0,]
            );
        }
    }
}

#[test]
fn aligned_payload_still_receives_a_full_padding_block() {
    for (length, total) in [(124u8, 128usize), (125, 256), (126, 256)] {
        let mut sample = vec![length, 0x41];
        sample.resize(1 + length as usize, 0xfe);
        let p = DxvaPacket::from_mp4(AvcHigh, &sample, 1).unwrap();
        let end = length as usize + 3;
        assert_eq!(p.bytes.len(), total);
        assert_eq!(&p.bytes[..3], &[0, 0, 1]);
        assert_eq!(&p.bytes[3..end], &sample[1..]);
        assert!(p.bytes[end..].iter().all(|&b| b == 0));
        assert_eq!(p.controls.len(), 10);
        assert_eq!(&p.controls[..4], &[0; 4]);
        assert_eq!(&p.controls[4..8], &(total as u32).to_le_bytes());
        assert_eq!(&p.controls[8..], &[0; 2]);
    }
}

#[test]
fn rejects_empty_truncated_or_unsupported_samples_without_partial_output() {
    for (sample, width) in [
        (&[][..], 1),
        (&[0], 1),
        (&[2, 0x65, 0x80], 0),
        (&[0, 0, 2, 0x65, 0x80], 3),
        (&[0xff; 4], 4),
        (&[2, 9, 0x10], 1),
        (&[2, 0x65, 0x80, 2, 0x65], 1),
        (&[2, 0x65, 0x80, 2, 0x67, 0x80], 1),
    ] {
        assert!(DxvaPacket::from_mp4(AvcHigh, sample, width).is_err());
    }
    for header in [[38, 0], [38, 2], [64, 1], [66, 1], [68, 1]] {
        let sample = [3, 38, 1, 0x80, 3, header[0], header[1], 0x80];
        assert!(DxvaPacket::from_mp4(HevcMain10, &sample, 1).is_err());
    }
}
