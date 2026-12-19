// SPDX-License-Identifier: MIT
//! rustc --test --edition 2021 tests/audio/usb.rs
#[path = "../../drivers/usb/audio/format.rs"]
mod format;

fn config(endpoint: &[u8], rates: &[u8], clock: bool) -> Vec<u8> {
    let mut raw = vec![
        9,
        2,
        0,
        0,
        2,
        1,
        0,
        0x80,
        50,
        9,
        4,
        3,
        0,
        0,
        1,
        2,
        0,
        0,
        9,
        4,
        3,
        2,
        1,
        1,
        2,
        0,
        0,
        7,
        36,
        1,
        1,
        0,
        1,
        0,
        (8 + rates.len()) as u8,
        36,
        2,
        1,
        2,
        2,
        16,
        (rates.len() / 3) as u8,
    ];
    raw.extend_from_slice(rates);
    raw.extend_from_slice(endpoint);
    raw.extend_from_slice(&[7, 37, 1, clock as u8, 0, 0, 0]);
    raw[2] = raw.len() as u8;
    raw
}

const FULL: [u8; 9] = [9, 5, 3, 9, 192, 0, 1, 0, 0];
const RATE: [u8; 3] = [0x80, 0xbb, 0];

#[test]
fn adaptive_stereo_and_synchronous_high_speed() {
    let raw = config(&FULL, &RATE, false);
    let out = format::select(&raw, false).unwrap();
    assert_eq!(
        (
            out.interface,
            out.alternate,
            out.endpoint,
            out.max_packet,
            out.set_rate
        ),
        (3, 2, 3, 192, false)
    );
    assert!(format::select(&raw, true).is_none());
    for end in 0..raw.len() {
        assert_eq!(format::select(&raw[..end], false), None);
    }
    let mut high = FULL;
    high[3] = 13;
    high[6] = 4;
    assert!(format::select(&config(&high, &RATE, false), true).is_some());
}

#[test]
fn reject_unsupported_formats_and_feedback() {
    for (offset, b) in [
        (2, 0),
        (2, 0x81),
        (3, 5),
        (3, 1),
        (3, 2),
        (4, 191),
        (5, 8),
        (6, 2),
        (8, 1),
    ] {
        let mut ep = FULL;
        ep[offset] = b;
        assert!(format::select(&config(&ep, &RATE, false), false).is_none());
    }
    for (index, value) in [
        (13, 1),
        (21, 0),
        (22, 2),
        (32, 3),
        (38, 1),
        (39, 3),
        (40, 24),
    ] {
        let mut raw = config(&FULL, &RATE, false);
        raw[index] = value;
        assert!(format::select(&raw, false).is_none(), "index {index}");
    }
}

#[test]
fn require_frequency_control_for_multiple_rates() {
    let rates = [0x44, 0xac, 0, 0x80, 0xbb, 0];
    assert!(format::select(&config(&FULL, &rates[..3], true), false).is_none());
    assert!(format::select(&config(&FULL, &rates, false), false).is_none());
    assert!(
        format::select(&config(&FULL, &rates, true), false)
            .unwrap()
            .set_rate
    );
}
