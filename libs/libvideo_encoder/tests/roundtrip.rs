use libvideo_encoder::{Encoder, Error};
use std::io::Write;
use std::process::{Command, Stdio};

fn decode(annex_b: &[u8]) -> Vec<u8> {
    let mut ff = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-xerror",
            "-threads",
            "1",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-pix_fmt",
            "yuvj420p",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("ffmpeg is required for the round-trip check");
    let mut stdin = ff.stdin.take().unwrap();
    let result = std::thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(annex_b).unwrap());
        ff.wait_with_output().unwrap()
    });
    assert!(result.status.success());
    result.stdout
}

#[test]
fn rejects_bad_inputs() {
    for (w, h) in [(0, 1), (1, 0), (4096, 2161), (65535, 1)] {
        assert!(matches!(Encoder::new(w, h), Err(Error::InvalidSize)));
    }
    let mut enc = Encoder::software(2, 2).unwrap();
    for stride in [1, 2, usize::MAX] {
        assert_eq!(enc.encode(&[0; 3], stride, false), Err(Error::InvalidFrame));
    }
    assert!(enc.encode(&[0; 4], 2, false).is_ok());
    assert!(enc.is_idr());
}

#[test]
fn portable_frames_are_bit_exact_across_wrap_padding_and_recovery() {
    // Odd resolution, nontrivial stride and poisoned unused tail.
    let mut enc = Encoder::software(45, 29).unwrap();
    assert_eq!(enc.coded_size(), (48, 32));
    let mut rgb = vec![0xff00ff; 51 * 29];
    let mut yuv = Vec::new();
    let mut h264 = Vec::new();
    let colors = [
        (0x000000, 0, 128, 128),
        (0xffffff, 255, 128, 128),
        (0xff0000, 54, 99, 255),
        (0x00ff00, 182, 30, 12),
        (0x0000ff, 18, 255, 116),
    ];
    let mut region = [0; 6];
    for n in 0..40 {
        if n % 4 != 0 {
            let pos = n % 6;
            region[pos] = (region[pos] + 1) % colors.len();
        }
        for y in 0..29 {
            for x in 0..45 {
                rgb[y * 51 + x] = colors[region[y / 16 * 3 + x / 16]].0;
            }
        }
        let bytes = enc.encode(&rgb, 51, n == 21).unwrap();
        if n % 4 == 0 && n != 0 {
            assert!(bytes.len() < 20);
        }
        h264.extend_from_slice(bytes);
        assert_eq!(enc.is_idr(), n == 0 || n == 21);
        for plane in 0..3 {
            let div = if plane == 0 { 1 } else { 2 };
            for y in 0..32 / div {
                for x in 0..48 / div {
                    let (_, yy, u, v) = colors[region[y * div / 16 * 3 + x * div / 16]];
                    yuv.push([yy, u, v][plane]);
                }
            }
        }
    }
    let got = decode(&h264);
    assert_eq!(got.len(), yuv.len());
    assert_eq!(got.iter().zip(&yuv).position(|(a, b)| a != b), None);
    println!(
        "{} frames, {} bytes -> {} bytes exact YUV420",
        40,
        h264.len(),
        got.len()
    );
}

#[test]
fn fresh_process_has_no_implicit_hardware() {
    assert!(matches!(
        Encoder::hardware(640, 480),
        Err(Error::Unsupported)
    ));
    assert!(!Encoder::new(640, 480).unwrap().is_hardware());
}

#[test]
fn one_pixel_extends_to_a_whole_block() {
    let mut enc = Encoder::software(1, 1).unwrap();
    let frame = enc.encode(&[0xffffffff], 1, false).unwrap();
    let decoded = decode(frame);
    assert_eq!(decoded.len(), 384);
    assert_eq!(decoded[..256], [255; 256]);
    assert_eq!(decoded[256..], [128; 128]);
}
