// SPDX-License-Identifier: MIT
//! Synthetic decoder configuration records. Payloads exercise NAL framing only.
use super::Config;
use crate::Profile::{AvcHigh, HevcMain, HevcMain10};
use alloc::{vec, vec::Vec};

const AVC_EXT: [u8; 4] = [0xfd, 0xf8, 0xf8, 0];

fn avcc(width: u8) -> Vec<u8> {
    vec![
        1,
        100,
        0,
        40,
        0xfc | (width - 1),
        0xe1, // one SPS
        0,
        5,
        0x67,
        100,
        0,
        40,
        0x80,
        1,
        0,
        2,
        0x68,
        0x80, // one PPS
    ]
}

fn hvcc(profile: u8, width: u8) -> Vec<u8> {
    let depth = if profile == 2 { 2 } else { 0 };
    let mut record = vec![
        1,
        profile,
        0,
        0,
        0,
        0, // compatibility
        0,
        0,
        0,
        0,
        0,
        0, // constraints
        120,
        0xf0,
        0,
        0xfc,
        0xfd,
        0xf8 | depth,
        0xf8 | depth,
        0,
        0,
        0x0c | (width - 1),
        3, // one temporal layer, three arrays
    ];
    for kind in [32, 33, 34] {
        record.extend_from_slice(&[0x80 | kind, 0, 1, 0, 3, kind << 1, 1, 0x80]);
    }
    record
}

fn sample(width: usize, nal: &[u8]) -> Vec<u8> {
    let mut bytes = (nal.len() as u32).to_be_bytes()[4 - width..].to_vec();
    bytes.extend_from_slice(nal);
    bytes
}

#[test]
fn avc_high_with_and_without_chroma_extension() {
    for width in [1, 2, 4] {
        for extension in [false, true] {
            let mut record = avcc(width);
            if extension {
                record.extend_from_slice(&AVC_EXT);
            }
            let config = Config::avcc(&record).unwrap();
            assert_eq!(config.profile, AvcHigh);
            assert_eq!(config.length_size, width as usize);
            assert!(config.vps.is_empty());
            assert_eq!(config.sps, [&record[8..13]]);
            assert_eq!(config.pps, [&record[16..18]]);
            let packet = config
                .packet(&sample(width as usize, &[0x65, 0x80]), 128)
                .unwrap();
            assert_eq!(packet.payload_len, 6);
            assert_eq!(&packet.bytes[..6], &[0, 0, 0, 1, 0x65, 0x80]);
            assert_eq!(packet.bytes.len(), 128);
            assert_eq!(packet.offsets, [0]);
            assert!(config
                .packet(&sample(width as usize, config.pps[0]), 1)
                .is_err());
        }
    }
}

#[test]
fn hevc_profiles_keep_each_array_and_forward_length_width() {
    for (profile, expected) in [(1, HevcMain), (2, HevcMain10)] {
        for width in [1, 2, 4] {
            let record = hvcc(profile, width);
            let config = Config::hvcc(&record).unwrap();
            assert_eq!(config.profile, expected);
            assert_eq!(config.length_size, width as usize);
            assert_eq!(config.vps, [&record[28..31]]);
            assert_eq!(config.sps, [&record[36..39]]);
            assert_eq!(config.pps, [&record[44..47]]);
            let slice = sample(width as usize, &[38, 1, 0x80]);
            let packet = config.packet(&slice, 8).unwrap();
            assert_eq!(packet.bytes, [0, 0, 0, 1, 38, 1, 0x80, 0]);
            assert_eq!(packet.payload_len, 7);
            assert_eq!(packet.offsets, [0]);
            assert_eq!(config.packet(&slice, 3).unwrap().bytes.len(), 9);
            assert!(config.packet(&slice, 0).is_err());
        }
    }
}

#[test]
fn truncated_records_never_yield_partial_sets() {
    let mut avc = avcc(4);
    let complete = avc.len();
    avc.extend_from_slice(&AVC_EXT);
    for end in 0..avc.len() {
        assert_eq!(
            Config::avcc(&avc[..end]).is_ok(),
            end == complete,
            "avcC at {end}"
        );
    }
    let hevc = hvcc(2, 4);
    for end in 0..hevc.len() {
        assert!(Config::hvcc(&hevc[..end]).is_err(), "hvcC at {end}");
    }
}

#[test]
fn reject_bad_avc_headers_lengths_and_extensions() {
    let mut record = avcc(4);
    record.extend_from_slice(&AVC_EXT);
    for (index, value) in [
        (0, 2),
        (1, 66),
        (4, 0xfe),
        (5, 0xe0),
        (6, 0xff),
        (7, 0),
        (8, 0xe7),
        (8, 0x68),
        (9, 77),
        (13, 0),
        (15, 0),
        (16, 0x67),
        (18, 0xfe),
        (19, 0xfa),
        (20, 0xfa),
        (21, 1),
    ] {
        let mut bad = record.clone();
        bad[index] = value;
        assert!(Config::avcc(&bad).is_err(), "avcC[{index}] = {value}");
    }
    // Preserve all subsequent field boundaries while shortening a set.
    for (length, last) in [(7, 12), (15, 17)] {
        let mut bad = avcc(4);
        bad[length] -= 1;
        bad.remove(last);
        assert!(Config::avcc(&bad).is_err());
    }
    record.push(0);
    assert!(Config::avcc(&record).is_err());
}

#[test]
fn reject_bad_hevc_arrays_layers_and_temporal_ids() {
    let record = hvcc(1, 4);
    for (index, value) in [
        (0, 2),
        (1, 3),
        (16, 0xfe),
        (17, 0xfa),
        (18, 0xfa),
        (21, 0x0e),
        (22, 0),
        (22, 4),
        (23, 0xa2),
        (24, 0xff),
        (25, 0),
        (27, 0),
        (28, 0xc0),
        (28, 0x41),
        (29, 9),
        (37, 0),
        (45, 2),
    ] {
        let mut bad = record.clone();
        bad[index] = value;
        assert!(Config::hvcc(&bad).is_err(), "hvcC[{index}] = {value}");
    }
    for start in [23, 31, 39] {
        let mut missing = record.clone();
        missing[22] -= 1;
        missing.drain(start..start + 8);
        assert!(Config::hvcc(&missing).is_err());
        let mut short = record.clone();
        short[start + 4] = 2;
        short.remove(start + 7);
        assert!(Config::hvcc(&short).is_err());
    }
    let mut trailing = record;
    trailing.push(0);
    assert!(Config::hvcc(&trailing).is_err());
}

#[test]
fn hevc_sei_arrays_are_checked_but_not_stored_as_parameter_sets() {
    let mut record = hvcc(2, 4);
    record[22] += 2;
    for kind in [39, 40] {
        record.extend_from_slice(&[kind, 0, 1, 0, 3, kind << 1, 2, 0x80]);
    }
    let config = Config::hvcc(&record).unwrap();
    assert_eq!(config.vps.len(), 1);
    assert_eq!(config.sps.len(), 1);
    assert_eq!(config.pps.len(), 1);
    record[61] = 0; // invalid temporal_id_plus1 in suffix SEI
    assert!(Config::hvcc(&record).is_err());
    record[61] = 2;
    record[55] = 39;
    record[60] = 39 << 1; // duplicate array with a matching NAL header
    assert!(Config::hvcc(&record).is_err());
}

#[test]
fn multiple_parameter_sets_in_one_record_keep_their_order() {
    let mut avc = avcc(1);
    avc[13] = 2;
    avc.extend_from_slice(&[0, 2, 0x68, 0x40]);
    let config = Config::avcc(&avc).unwrap();
    assert_eq!(config.pps, [&avc[16..18], &avc[20..22]]);

    let mut hevc = hvcc(1, 2);
    hevc[41] = 2;
    hevc.extend_from_slice(&[0, 3, 68, 1, 0x40]);
    let config = Config::hvcc(&hevc).unwrap();
    assert_eq!(config.pps, [&hevc[44..47], &hevc[49..52]]);
}
