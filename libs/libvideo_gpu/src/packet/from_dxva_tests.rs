// SPDX-License-Identifier: MIT
use super::{Packet, Profile::*, MAX_ALIGNMENT, MAX_NALS};
use alloc::vec;

const ONE: [u8; 10] = [0, 0, 0, 0, 128, 0, 0, 0, 0, 0];
const TWO: [u8; 20] = [0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 8, 0, 0, 0, 120, 0, 0, 0, 0, 0];

fn avc() -> [u8; 128] {
    let mut bytes = [0; 128];
    bytes[..13].copy_from_slice(&[0, 0, 1, 0x65, 0, 0, 3, 1, 0, 0, 1, 0x65, 0x80]);
    bytes
}

#[test]
fn expands_each_prefix_preserving_escaped_bytes_and_final_padding() {
    let p = Packet::from_dxva(AvcHigh, &avc(), &TWO, 96).unwrap();
    assert_eq!(p.offsets, [0, 9]);
    assert_eq!(p.payload_len, 130);
    assert_eq!(p.bytes.len(), 192);
    assert_eq!(
        &p.bytes[..15],
        &[0, 0, 0, 1, 0x65, 0, 0, 3, 1, 0, 0, 0, 1, 0x65, 0x80]
    );
    assert!(p.bytes[15..].iter().all(|&b| b == 0));
    assert!(!p.end_of_sequence && !p.end_of_stream);
}

#[test]
fn hevc_preserves_a_full_dxva_padding_block_before_vulkan_alignment() {
    let mut bytes = [0u8; 256];
    bytes[..5].copy_from_slice(&[0, 0, 1, 38, 1]);
    bytes[5..128].fill(0x80);
    let controls = [0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    for profile in [HevcMain, HevcMain10] {
        let p = Packet::from_dxva(profile, &bytes, &controls, 128).unwrap();
        assert_eq!(p.offsets, [0]);
        assert_eq!(p.payload_len, 257);
        assert_eq!(p.bytes.len(), 384);
        assert_eq!(&p.bytes[1..257], &bytes);
        assert!(p.bytes[257..].iter().all(|&b| b == 0));
    }
}

#[test]
fn rejects_partial_records_gaps_overlap_chopping_and_invalid_lengths() {
    for ctl in [&TWO[..0], &TWO[..9], &TWO[..10], &TWO[..19]] {
        assert!(Packet::from_dxva(AvcHigh, &avc(), ctl, 1).is_err());
    }
    for (index, value) in [
        (0, 1),
        (4, 0),
        (4, 3),
        (8, 1),
        (10, 7),
        (10, 9),
        (14, 119),
        (14, 121),
        (19, 1),
    ] {
        let mut ctl = TWO;
        ctl[index] = value;
        assert!(
            Packet::from_dxva(AvcHigh, &avc(), &ctl, 1).is_err(),
            "{index}"
        );
    }
    let mut ctl = TWO;
    ctl[14..18].fill(0xff);
    assert!(Packet::from_dxva(AvcHigh, &avc(), &ctl, 1).is_err());
}

#[test]
fn rejects_excess_slices_even_when_all_records_fit() {
    let mut bytes = vec![];
    let mut ctl = vec![];
    for i in 0..=MAX_NALS {
        ctl.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        ctl.extend_from_slice(&[if i == MAX_NALS { 128 } else { 5 }, 0, 0, 0, 0, 0]);
        bytes.extend_from_slice(&[0, 0, 1, 0x65, 0x80]);
    }
    bytes.resize(MAX_NALS * 5 + 128, 0);
    assert!(Packet::from_dxva(AvcHigh, &bytes, &ctl, 1).is_err());
}

#[test]
fn rejects_hidden_slices_corrupt_headers_and_bad_alignment() {
    // Merging two valid slices hides the second start code inside the first.
    assert!(Packet::from_dxva(AvcHigh, &avc(), &ONE, 1).is_err());
    for (index, value) in [(2, 0), (3, 0xe5), (10, 2), (11, 0x67), (11, 0x06)] {
        let mut bytes = avc();
        bytes[index] = value;
        assert!(
            Packet::from_dxva(AvcHigh, &bytes, &TWO, 1).is_err(),
            "{index}"
        );
    }
    let mut bytes = [0; 128];
    bytes[..6].copy_from_slice(&[0, 0, 1, 38, 0, 0x80]);
    assert!(Packet::from_dxva(HevcMain, &bytes, &ONE, 1).is_err());
    for alignment in [0, MAX_ALIGNMENT + 1, u64::MAX] {
        assert!(Packet::from_dxva(AvcHigh, &avc(), &TWO, alignment).is_err());
    }
}

#[test]
fn rejects_a_different_picture_kind_or_zero_fill_instead_of_slice_data() {
    let mut bytes = avc();
    bytes[11] = 0x41;
    assert!(Packet::from_dxva(AvcHigh, &bytes, &TWO, 1).is_err());
    bytes[11] = 0x65;
    bytes[12] = 0;
    assert!(Packet::from_dxva(AvcHigh, &bytes, &TWO, 1).is_err());
}

#[test]
fn expanded_prefix_and_alignment_count_towards_the_limit() {
    let bytes = vec![0; super::MAX_BYTES];
    let mut control = ONE;
    control[4..8].copy_from_slice(&(super::MAX_BYTES as u32).to_le_bytes());
    assert_eq!(
        Packet::from_dxva(AvcHigh, &bytes, &control, 1).unwrap_err(),
        "video packet too large"
    );
    let len = super::MAX_BYTES - 1;
    control[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    assert_eq!(
        Packet::from_dxva(AvcHigh, &bytes[..len], &control, 96).unwrap_err(),
        "video packet too large"
    );
}

#[test]
fn device_alignment_preserves_the_checked_packet_and_slice_offsets() {
    let mut packet = Packet::from_dxva(AvcHigh, &avc(), &TWO, 1).unwrap();
    let input = packet.bytes.clone();
    for alignment in [0, MAX_ALIGNMENT + 1] {
        assert!(packet.align_for_device(alignment).is_err());
        assert_eq!(packet.bytes, input);
    }
    for (alignment, expected) in [(96, 192), (4096, 4096), (1, 130)] {
        packet.align_for_device(alignment).unwrap();
        assert_eq!(packet.offsets, [0, 9]);
        assert_eq!(packet.payload_len, input.len());
        assert_eq!(packet.bytes.len(), expected);
        assert!(packet.bytes.starts_with(&input));
        assert!(packet.bytes[input.len()..].iter().all(|&b| b == 0));
    }
}
