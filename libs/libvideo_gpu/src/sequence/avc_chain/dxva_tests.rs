// SPDX-License-Identifier: MIT
//! Use only parameter sets from the generated 128x96 x264 fixture.
//! The synthetic slice headers below contain no encoded macroblocks.
use super::{Config, DxvaAvcChain, Profile};
use alloc::vec;

fn config() -> Config<'static> {
    const SPS: &[u8] = &[
        0x67, 0x64, 0, 0x0a, 0xac, 0xb4, 0x10, 0x6d, 0x80, 0x88, 0, 0, 3, 0, 8, 0, 0, 3, 0, 0x80,
        0x78, 0x91, 0x35,
    ];
    const PPS: &[u8] = &[0x68, 0xee, 0x0f, 0x2c, 0x8b];
    Config {
        profile: Profile::AvcHigh,
        length_size: 1,
        sps: vec![SPS],
        pps: vec![PPS],
        vps: vec![],
    }
}

// One length-prefixed I slice, PPS 0, frame_num 0, idr_pic_id 0.
const IDR: &[u8] = &[3, 0x65, 0xb8, 0x4f];

fn predicted(index: u8) -> [u8; 4] {
    // First MB, P, PPS 0, four-bit frame_num, default list and marking,
    // CABAC init 0, zero QP delta and zero deblocking offsets.
    [3, 0x41, 0xe0 | ((index & 15) << 1), 0x3f]
}

#[test]
fn feedback_and_poc_continue_through_frame_number_wrap() {
    let cfg = config();
    let (mut chain, first) = DxvaAvcChain::start(&cfg, IDR).unwrap();
    let p = &first.picture.parameters;
    assert_eq!(&p[..6], &[7, 0, 5, 0, 0, 1]);
    assert_ne!(p[7] & 0x80, 0);
    assert_eq!(&p[12..16], &1u32.to_le_bytes());
    assert_eq!(&p[16..32], &[0xff; 16]);
    assert_eq!(&p[208..216], &[0; 8]);
    assert_eq!(p[217], 2);
    assert_eq!(first.picture.matrix, [16; 224]);
    assert_eq!(&first.packet.bytes[..6], &[0, 0, 1, 0x65, 0xb8, 0x4f]);

    for i in 1..=18u8 {
        let sample = predicted(i);
        let frame = chain.push(&sample).unwrap();
        let p = &frame.picture.parameters;
        assert_eq!(p[4], i % 2);
        assert_eq!(p[7] & 0x80, 0);
        assert_eq!(&p[12..16], &(u32::from(i) + 1).to_le_bytes());
        assert_eq!(p[16], (i - 1) % 2);
        assert_eq!(&p[17..32], &[0xff; 15]);
        for field in [0, 4] {
            assert_eq!(
                &p[32 + field..36 + field],
                &(2 * i32::from(i)).to_le_bytes()
            );
            assert_eq!(
                &p[40 + field..44 + field],
                &(2 * i32::from(i - 1)).to_le_bytes()
            );
        }
        assert_eq!(&p[176..178], &u16::from((i - 1) % 16).to_le_bytes());
        assert_eq!(&p[208..212], &3u32.to_le_bytes()); // both fields of ref 0
        assert_eq!(&p[214..216], &u16::from(i % 16).to_le_bytes());
        assert_eq!(frame.picture.matrix, first.picture.matrix);
        assert_eq!(frame.packet.controls, [0, 0, 0, 0, 128, 0, 0, 0, 0, 0]);
        assert_eq!(frame.packet.bytes.len(), 128);
        assert_eq!(&frame.packet.bytes[..3], &[0, 0, 1]);
        assert_eq!(&frame.packet.bytes[3..6], &sample[1..]);
        assert!(frame.packet.bytes[6..].iter().all(|&b| b == 0));
    }
}

#[test]
fn rejected_gap_does_not_consume_feedback_or_replace_the_reference() {
    let cfg = config();
    assert!(DxvaAvcChain::start(&cfg, &predicted(1)).is_err());
    let (mut chain, _) = DxvaAvcChain::start(&cfg, IDR).unwrap();
    chain.push(&predicted(1)).unwrap();
    assert!(chain.push(&predicted(3)).is_err());
    let retry = chain.push(&predicted(2)).unwrap();
    let p = &retry.picture.parameters;
    assert_eq!((p[4], p[16]), (0, 1));
    assert_eq!(&p[12..16], &3u32.to_le_bytes());
    assert_eq!(&p[176..178], &1u16.to_le_bytes());
    assert_eq!(&p[40..44], &2i32.to_le_bytes());
}

#[test]
fn end_markers_keep_last_slice_and_stop_the_chain() {
    let cfg = config();
    for marker in [10, 11] {
        let (mut chain, _) = DxvaAvcChain::start(&cfg, IDR).unwrap();
        let mut last = predicted(1).to_vec();
        last.extend_from_slice(&[1, marker]);
        let frame = chain.push(&last).unwrap();
        assert_eq!(frame.packet.end_of_sequence, marker == 10);
        assert_eq!(frame.packet.end_of_stream, marker == 11);
        assert_eq!(frame.packet.controls.len(), 10);
        assert!(frame.packet.bytes[6..].iter().all(|&b| b == 0));
        assert!(chain.push(&predicted(2)).is_err());

        let mut only = IDR.to_vec();
        only.extend_from_slice(&[1, marker]);
        let (mut ended, _) = DxvaAvcChain::start(&cfg, &only).unwrap();
        assert!(ended.push(&predicted(1)).is_err());
    }
}

#[test]
fn restart_clears_dpb_but_keeps_decoder_feedback() {
    let cfg = config();
    let (mut chain, _) = DxvaAvcChain::start(&cfg, IDR).unwrap();
    assert!(chain.restart(&cfg, &predicted(1)).is_err());
    let first = chain.push(&predicted(1)).unwrap();
    assert_eq!(first.picture.parameters[12], 2);
    let mut last = predicted(2).to_vec();
    last.extend_from_slice(&[1, 10, 1, 11]);
    chain.push(&last).unwrap();
    assert!(chain.push(&predicted(3)).is_err());
    let idr = chain.restart(&cfg, IDR).unwrap().picture.parameters;
    assert_eq!((idr[4], idr[12]), (1, 4));
    assert_eq!(idr[16..32], [0xff; 16]);
    assert_eq!(idr[32..48], [0; 16]);
    assert_eq!(idr[208..216], [0; 8]);
    let p = chain.push(&predicted(1)).unwrap().picture.parameters;
    assert_eq!((p[4], p[12], p[16]), (0, 5, 1));
    assert_eq!(&p[40..48], &[0; 8]);
}
