// SPDX-License-Identifier: MIT
//! Descriptor fixtures only. No USB controller or media capture.
#[path = "../../kernel/src/drivers/usb/media.rs"]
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
