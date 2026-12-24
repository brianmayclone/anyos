// SPDX-License-Identifier: MIT
//! Descriptor and packet fixtures only. No USB controller or media capture.
#[path = "../../drivers/usb/media.rs"]
mod media;
use media::{discover, RECORD};
fn config(parts: &[&[u8]]) -> Vec<u8> {
    let mut raw = vec![9, 2, 0, 0, 2, 1, 0, 128, 50];
    for part in parts {
        raw.extend_from_slice(part);
    }
    let n = raw.len() as u16;
    raw[2..4].copy_from_slice(&n.to_le_bytes());
    raw
}
const VIDEO: &[u8] = &[9, 4, 1, 0, 0, 14, 2, 0, 0];
const HEADER: &[u8] = &[14, 36, 1, 1, 55, 0, 129, 0, 1, 0, 0, 0, 1, 0];
const JPEG: &[u8] = &[11, 36, 6, 1, 1, 0, 1, 0, 0, 0, 0];
const FRAME: &[u8] = &[
    30, 36, 7, 1, 0, 128, 2, 224, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 21, 22, 5, 0, 1, 21, 22,
    5, 0,
];
const ALT: &[u8] = &[9, 4, 1, 1, 1, 14, 2, 0, 0];
const ISO: &[u8] = &[7, 5, 129, 1, 0, 4, 1];
const BULK: &[u8] = &[7, 5, 129, 2, 0, 2, 0];
const AUDIO: &[u8] = &[9, 4, 2, 1, 1, 1, 2, 0, 0];
const GENERAL: &[u8] = &[7, 36, 1, 2, 1, 1, 0];
const PCM: &[u8] = &[14, 36, 2, 1, 2, 2, 16, 2, 68, 172, 0, 128, 187, 0];
const MIC: &[u8] = &[9, 5, 130, 5, 192, 0, 1, 0, 0];
const SPK: &[u8] = &[9, 5, 2, 9, 192, 0, 1, 0, 0];
#[test]
fn camera_alternates_and_composite_microphone() {
    let raw = config(&[
        VIDEO, HEADER, JPEG, FRAME, ALT, ISO, ALT, ISO, AUDIO, GENERAL, PCM, MIC,
    ]);
    let mut buf = [0; 4 * RECORD];
    assert_eq!(discover(&raw, &mut buf), 2);
    assert_eq!(&buf[..12], &[1, 1, 1, 129, 1, 1, 1, 1, 128, 2, 224, 1]);
    assert_eq!(&buf[12..16], &333333u32.to_le_bytes());
    assert_eq!(
        &buf[RECORD..RECORD + 12],
        &[2, 2, 1, 130, 1, 3, 0, 0, 2, 0, 16, 0]
    );
    assert_eq!(&buf[RECORD + 12..RECORD + 16], &48000u32.to_le_bytes());
    assert_eq!(discover(&raw, &mut buf[..RECORD]), 1);
    assert_eq!(discover(&raw, &mut buf[..RECORD - 1]), 0);
}
#[test]
fn yuy2_bulk_format() {
    let mut f = vec![27, 36, 4, 3, 1];
    f.extend_from_slice(b"YUY2\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71");
    f.extend_from_slice(&[16, 1, 0, 0, 0, 0]);
    let mut frame = FRAME.to_vec();
    frame[2] = 5;
    let mut buf = [0; RECORD];
    assert_eq!(
        discover(&config(&[VIDEO, HEADER, &f, &frame, BULK]), &mut buf),
        1
    );
    assert_eq!(&buf[..8], &[1, 1, 0, 129, 2, 2, 3, 1]);
    f[6] = 0;
    assert_eq!(
        discover(&config(&[VIDEO, HEADER, &f, &frame, BULK]), &mut buf),
        0
    );
}
#[test]
fn skip_feedback_and_non_pcm() {
    let mut feedback = MIC.to_vec();
    feedback[3] = 0x11;
    let mut buf = [0; RECORD * 2];
    let raw = config(&[AUDIO, GENERAL, PCM, SPK, &feedback]);
    assert_eq!(discover(&raw, &mut buf), 1);
    assert_eq!(buf[0], 3);
    assert_eq!(discover(&config(&[AUDIO, PCM, MIC]), &mut buf), 0);
    assert_eq!(discover(&config(&[AUDIO, GENERAL, PCM, BULK]), &mut buf), 0);
}
#[test]
fn no_cross_interface_or_truncated_modes() {
    let raw = config(&[VIDEO, HEADER, JPEG, FRAME, ALT, ISO]);
    for n in 0..raw.len() {
        assert_eq!(discover(&raw[..n], &mut [0; RECORD]), 0);
    }
    for n in 0..raw.len() {
        let mut bad = raw.clone();
        bad[n] = 0xff;
        let _ = discover(&bad, &mut [0; RECORD]);
    }
    let mut other = ALT.to_vec();
    other[2] = 3;
    assert_eq!(
        discover(
            &config(&[VIDEO, HEADER, JPEG, FRAME, &other, ISO]),
            &mut [0; RECORD]
        ),
        0
    );
    assert_eq!(
        discover(
            &config(&[VIDEO, HEADER, JPEG, &FRAME[..20], ALT, ISO]),
            &mut [0; RECORD]
        ),
        0
    );
}

#[test]
fn interval_must_be_supported() {
    let mut frame = FRAME.to_vec();
    let valid = |f: &[u8]| discover(&config(&[VIDEO, HEADER, JPEG, f, BULK]), &mut [0; RECORD]);
    frame[26] ^= 1;
    assert_eq!(valid(&frame), 0);
    frame[25] = 0;
    frame[0] = 38;
    frame[26..].copy_from_slice(&333330u32.to_le_bytes());
    frame.extend_from_slice(&500000u32.to_le_bytes());
    frame.extend_from_slice(&3u32.to_le_bytes());
    assert_eq!(valid(&frame), 1);
    frame[34] = 2;
    assert_eq!(valid(&frame), 0);
}

#[test]
fn probe_bounds_and_mjpeg_resync() {
    let mut mode = [0; RECORD];
    assert_eq!(
        discover(&config(&[VIDEO, HEADER, JPEG, FRAME, BULK]), &mut mode),
        1
    );
    let probe = media::uvc::Probe::from_record(&mode).unwrap();
    let mut reply = [0; 34];
    assert!(!probe.encode(&mut reply[..24]));
    assert!(probe.encode(&mut reply));
    assert_eq!(&reply[..8], &[1, 0, 1, 1, 21, 22, 5, 0]);
    let limit = 6;
    assert!(probe.accept(&reply, 8, limit).is_none());
    reply[18] = 6;
    reply[22] = 8;
    assert!(probe.accept(&reply, 7, limit).is_none());
    assert!(probe.accept(&reply, 8, 5).is_none());
    reply[3] = 2;
    assert!(probe.accept(&reply, 8, limit).is_none());
    reply[3] = 1;
    let mut stream = probe.accept(&reply, 8, limit).unwrap();
    let start = [2, 0, 255, 216, 1];
    let end = [2, 2, 2, 255, 217];
    let next = [2, 3, 255, 216, 255, 217];
    assert!(stream.push(&start).is_none());
    assert_eq!(stream.push(&end).unwrap(), &[255, 216, 1, 2, 255, 217]);
    assert!(stream.push(&end).is_none());
    assert_eq!(stream.push(&next).unwrap(), &next[2..]);
    for bad in [
        &[][..],
        &[1],
        &[1, 0],
        &[2, 64],
        &[2, 4],
        &[2, 8],
        &[2, 0, 1, 2, 3, 4],
        &[2, 2, 0, 0],
    ] {
        assert!(stream.push(&start).is_none());
        assert!(stream.push(bad).is_none());
        assert!(stream.push(&end).is_none());
        assert_eq!(stream.push(&next).unwrap(), &next[2..]);
    }
}

#[test]
fn uncompressed_frame_requires_exact_length() {
    let mut mode = [0; RECORD];
    mode[..16].copy_from_slice(&[1, 1, 0, 129, 2, 2, 1, 1, 2, 0, 1, 0, 21, 22, 5, 0]);
    let probe = media::uvc::Probe::from_record(&mode).unwrap();
    let mut reply = [0; 26];
    assert!(probe.encode(&mut reply));
    reply[18] = 4;
    reply[22] = 16;
    let limit = 4;
    let mut stream = probe.accept(&reply, 16, limit).unwrap();
    assert!(stream.push(&[2, 2, 1, 2, 3]).is_none());
    assert_eq!(
        stream.push(&[6, 7, 0, 0, 0, 0, 1, 2, 3, 4]).unwrap(),
        &[1, 2, 3, 4]
    );
}

#[test]
fn bulk_commit_requires_a_bounded_negotiated_reply() {
    let mut mode = [0; RECORD];
    assert_eq!(
        discover(&config(&[VIDEO, HEADER, JPEG, FRAME, BULK]), &mut mode),
        1
    );
    for (size, payload, expected) in [(6u32, 8u32, true), (7, 8, false), (6, 9, false)] {
        let mut calls = Vec::new();
        let limit = 6;
        let stream = media::uvc::negotiate(&mode, 8, limit, |req, sel, data| {
            calls.push((req, sel));
            match (req, sel) {
                (0x85, 0x100) => data.copy_from_slice(&34u16.to_le_bytes()),
                (1, 0x100) => assert_eq!(&data[..4], &[1, 0, 1, 1]),
                (0x81, 0x100) => {
                    data[18..22].copy_from_slice(&size.to_le_bytes());
                    data[22..26].copy_from_slice(&payload.to_le_bytes());
                    data[33] = 45;
                }
                (1, 0x200) => assert_eq!(data[33], 45),
                _ => panic!(),
            }
            Some(data.len())
        });
        assert_eq!(stream.is_some(), expected);
        assert_eq!(calls.len(), if expected { 4 } else { 3 });
        if let Some(s) = stream {
            assert_eq!(s.transfer_size(), 8);
            assert_eq!(s.frame_size(), 6);
        }
    }
}

#[test]
fn reconnect_and_bad_endpoint_modes() {
    let mut buffer = [0; RECORD];
    let input = config(&[AUDIO, GENERAL, PCM, MIC]);
    assert_eq!(discover(&input, &mut buffer), 1);
    assert_eq!(buffer[0], 2);
    assert_eq!(discover(&config(&[]), &mut buffer), 0);
    assert_eq!(
        discover(&config(&[AUDIO, GENERAL, PCM, SPK]), &mut buffer),
        1
    );
    assert_eq!(buffer[0], 3);
    for general in [&[3, 36, 1][..], &[7, 36, 1, 1, 0, 3, 0]] {
        assert_eq!(
            discover(&config(&[AUDIO, GENERAL, PCM, general, MIC]), &mut buffer),
            0
        );
    }
    for endpoint in [
        &[7, 5, 129, 1, 0, 4, 0][..],
        &[7, 5, 129, 1, 0, 28, 1],
        &[7, 5, 129, 2, 0, 10, 1],
    ] {
        assert_eq!(
            discover(
                &config(&[VIDEO, HEADER, JPEG, FRAME, ALT, endpoint]),
                &mut buffer
            ),
            0
        );
    }
    assert_eq!(
        discover(
            &config(&[VIDEO, HEADER, JPEG, &[3, 36, 6], FRAME, BULK]),
            &mut buffer
        ),
        0
    );
}

#[test]
fn isochronous_setting_with_just_enough_bandwidth() {
    let alt = |n| [9, 4, 1, n, 1, 14, 2, 0, 0];
    let ep = |size: u16, interval| {
        let s = size.to_le_bytes();
        [7, 5, 129, 5, s[0], s[1], interval]
    };
    let raw = config(&[
        VIDEO, HEADER, JPEG, FRAME,
        &alt(1), &ep(128, 1),
        &alt(2), &ep(1024, 1),
        &alt(3), &ep(0x0800 | 1024, 1),
        &alt(4), &ep(0x1000 | 1024, 1),
        AUDIO, GENERAL, PCM, MIC,
    ]);
    let mut mode = [0; RECORD];
    assert_eq!(discover(&raw, &mut mode), 1);
    assert_eq!((mode[2], mode[4]), (1, 1));
    let find = |payload| media::alternate(&raw, 1, 129, payload).map(|a| (a.number, a.packet, a.packets));
    assert_eq!(find(100), Some((1, 128, 1)));
    assert_eq!(find(129), Some((2, 1024, 1)));
    assert_eq!(find(2000), Some((3, 1024, 2)));
    assert_eq!(find(3072), Some((4, 1024, 3)));
    assert_eq!(find(3073), None);
    assert_eq!(media::alternate(&raw, 2, 130, 1), None);
    assert_eq!(media::alternate(&raw[..raw.len() - 1], 1, 129, 1), None);
}

#[test]
fn padded_jpeg_and_handover_of_a_frame() {
    let mut mode = [0; RECORD];
    assert_eq!(discover(&config(&[VIDEO, HEADER, JPEG, FRAME, ALT, ISO]), &mut mode), 1);
    let mut stream = media::uvc::negotiate(&mode, 16, 16, |req, _, data| {
        match req {
            0x85 => data.copy_from_slice(&26u16.to_le_bytes()),
            0x81 => {
                data[18] = 12;
                data[22] = 16;
            }
            _ => {}
        }
        Some(data.len())
    })
    .unwrap();
    assert!(stream.push(&[2, 0, 0xff, 0xd8, 7]).is_none());
    // A header without content belongs to every isochronous stream.
    assert!(stream.push(&[2, 0]).is_none());
    assert_eq!(
        stream.push(&[2, 2, 0xff, 0xd9, 0, 0, 0]).unwrap(),
        &[0xff, 0xd8, 7, 0xff, 0xd9]
    );
    let mut image = vec![0; 12];
    assert_eq!(stream.take(&mut image), 5);
    assert_eq!(&image[..5], &[0xff, 0xd8, 7, 0xff, 0xd9]);
    assert_eq!(stream.take(&mut image), 0);
    assert_eq!(stream.take(&mut Vec::new()), 0);
}
