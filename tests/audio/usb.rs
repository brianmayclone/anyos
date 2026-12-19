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

fn uac2() -> Vec<u8> {
    let mut raw = vec![
        9, 2, 0, 0, 2, 1, 0, 128, 50, 8, 11, 4, 2, 1, 0, 32, 0, 9, 4, 4, 0, 0, 1, 1, 32, 0, 9, 36,
        1, 0, 2, 1, 34, 0, 0, 8, 36, 10, 7, 7, 7, 0, 0, 17, 36, 2, 3, 1, 1, 0, 7, 2, 3, 0, 0, 0, 0,
        0, 0, 0, 9, 4, 5, 0, 0, 1, 2, 32, 0, 9, 4, 5, 1, 1, 1, 2, 32, 0, 16, 36, 1, 3, 0, 1, 1, 0,
        0, 0, 2, 3, 0, 0, 0, 0, 6, 36, 2, 1, 2, 16, 7, 5, 1, 13, 192, 0, 4, 8, 37, 1, 0, 0, 0, 0,
        0,
    ];
    raw[2] = raw.len() as u8;
    raw
}

#[test]
fn uac2_binds_only_its_own_stream_terminal_and_clock() {
    let raw = uac2();
    let mode = format::select(&raw, true).unwrap();
    assert_eq!((mode.interface, mode.alternate, mode.endpoint), (5, 1, 1));
    let clock = mode.clock.unwrap();
    assert_eq!(clock.index, 0x704);
    assert!(clock.writable && clock.validity);
    assert!(format::select(&raw, false).is_none());
    for end in 0..raw.len() {
        assert_eq!(format::select(&raw[..end], true), None);
    }
    for (index, value) in [
        (12, 1),
        (24, 0),
        (37, 11),
        (40, 2),
        (46, 7),
        (50, 1),
        (51, 1),
        (81, 4),
        (84, 2),
        (88, 1),
        (99, 24),
        (103, 5),
    ] {
        let mut bad = raw.clone();
        bad[index] = value;
        assert!(format::select(&bad, true).is_none(), "index {index}");
    }
}

#[test]
fn uac2_requires_supported_rate_step_readback_and_clock_validity() {
    let clock = format::select(&uac2(), true).unwrap().clock.unwrap();
    for (res, switched, valid) in [
        (100, true, true),
        (100, false, true),
        (128, true, true),
        (100, true, false),
    ] {
        let mut wrote = false;
        let result = clock.prepare(|request, selector, write, data| {
            match (request, selector, write) {
                (1, 1, false) => data.copy_from_slice(
                    &if wrote && switched {
                        48000u32
                    } else {
                        44100u32
                    }
                    .to_le_bytes(),
                ),
                (2, 1, false) => {
                    let mut full = vec![1, 0];
                    for n in [44100u32, 96000, res] {
                        full.extend(n.to_le_bytes());
                    }
                    data.copy_from_slice(&full[..data.len()]);
                }
                (1, 1, true) => {
                    assert_eq!(data, &48000u32.to_le_bytes());
                    wrote = true;
                }
                (1, 2, false) => data[0] = valid as u8,
                _ => panic!(),
            }
            Ok(())
        });
        assert_eq!(wrote, res == 100);
        assert_eq!(result.is_ok(), res == 100 && switched && valid);
    }
}

#[test]
fn uac2_fixed_clocks_are_read_only() {
    let clock = format::uac2::Clock {
        index: 7,
        writable: false,
        validity: false,
    };
    for hz in [44100u32, 48000] {
        let result = clock.prepare(|request, selector, write, data| {
            assert_eq!((request, selector, write), (1, 1, false));
            data.copy_from_slice(&hz.to_le_bytes());
            Ok(())
        });
        assert_eq!(result.is_ok(), hz == 48000);
    }
}

#[test]
fn active_uac2_reports_one_bounded_pcm_mode() {
    let mut row = [0xaa; 25];
    assert_eq!(format::active_uac2(&uac2(), true, &mut row[..23]), 0);
    assert_eq!(row, [0xaa; 25]);
    assert_eq!(format::active_uac2(&uac2(), true, &mut row), 24);
    assert_eq!(&row[..8], &[3, 5, 1, 1, 1, 3, 0, 0]);
    assert_eq!(&row[8..16], &[2, 0, 16, 0, 128, 187, 0, 0]);
    assert_eq!(&row[22..], &[192, 0, 0xaa]);
}

#[path = "../../drivers/usb/audio/input.rs"]
mod input;

fn microphone() -> Vec<u8> {
    let mut raw = vec![
        9, 2, 0, 0, 2, 1, 0, 128, 50, 9, 4, 0, 0, 0, 1, 1, 0, 0, 9, 36, 1, 0, 1, 39, 0, 1, 1, 12,
        36, 2, 1, 1, 2, 0, 1, 0, 0, 0, 0, 9, 36, 6, 2, 1, 1, 0, 0, 0, 9, 36, 3, 3, 1, 1, 0, 2, 0,
        9, 4, 1, 0, 0, 1, 2, 0, 0, 9, 4, 1, 1, 1, 1, 2, 0, 0, 7, 36, 1, 3, 0, 1, 0, 11, 36, 2, 1,
        1, 2, 16, 1, 128, 187, 0, 9, 5, 129, 13, 96, 0, 1, 0, 0, 7, 37, 1, 0, 0, 0, 0,
    ];
    raw[2] = raw.len() as u8;
    raw
}

#[test]
fn mic_requires_a_real_route_fixed_rate_and_input_endpoint() {
    let raw = microphone();
    let m = input::select(&raw, false).unwrap();
    assert_eq!(
        (m.interface, m.alternate, m.endpoint, m.packet, m.channels),
        (1, 1, 129, 96, 1)
    );
    for n in 0..raw.len() {
        assert_eq!(input::select(&raw[..n], false), None);
    }
    for (offset, b) in [
        (26, 4),
        (32, 6),
        (43, 2),
        (55, 5),
        (85, 2),
        (90, 68),
        (95, 1),
        (96, 17),
        (97, 192),
        (99, 2),
    ] {
        let mut bad = raw.clone();
        bad[offset] = b;
        assert_eq!(input::select(&bad, false), None, "offset {offset}");
    }
    let mut stereo = raw;
    stereo[34] = 2;
    stereo[86] = 2;
    stereo[97] = 192;
    stereo[99] = 4;
    assert_eq!(input::select(&stereo, true).unwrap().channels, 2);
}

#[test]
fn mic_only_returns_whole_stereo_frames_and_applies_input_gain() {
    let mut buf = [255; 9];
    assert_eq!(input::convert(&[0, 128, 4, 0, 8], &mut buf, 1, 50), 8);
    assert_eq!(buf, [0, 192, 0, 192, 2, 0, 2, 0, 255]);
    assert_eq!(input::convert(&[1, 2, 3, 4], &mut buf, 2, 100), 4);
    assert_eq!(&buf[..4], &[1, 2, 3, 4]);
    assert_eq!(input::convert(&[1, 2, 3, 4], &mut buf, 2, 0), 4);
    assert_eq!(&buf[..4], &[0; 4]);
}
