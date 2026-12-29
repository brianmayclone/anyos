// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Hosted checks of the userspace WAV converter and short-write handling.
//! Run with rustc --test --edition 2021 tests/audio/wav.rs.

use std::cell::RefCell;

#[allow(dead_code)]
#[path = "../../libs/stdlib/src/audio.rs"]
mod audio;

#[derive(Default)]
struct Sink {
    pcm: Vec<u8>,
    calls: usize,
    elapsed: u32,
    response: Option<u32>,
    after_first_write: Option<u32>,
}

thread_local!(static SINK: RefCell<Sink> = RefCell::new(Sink::default()));

mod sys {
    pub fn uptime_ms() -> u32 {
        super::SINK.with(|s| s.borrow().elapsed)
    }
}

mod process {
    pub fn sleep(ms: u32) {
        super::SINK.with(|s| {
            let mut s = s.borrow_mut();
            s.elapsed = s.elapsed.wrapping_add(ms);
        });
    }
}

mod raw {
    pub const SYS_AUDIO_WRITE: u32 = 1;
    pub const SYS_AUDIO_CTL: u32 = 2;

    pub fn syscall3(_: u32, _: u64, _: u64, _: u64) -> u32 {
        panic!("unexpected mixer mutation during WAV conversion")
    }

    pub fn syscall2(command: u32, arg: u64, len: u64) -> u32 {
        if command == SYS_AUDIO_CTL {
            assert_eq!(arg, 4);
            return 1;
        }
        assert_eq!(command, SYS_AUDIO_WRITE);
        assert!(len > 0 && len <= 16 * 1024 && len % 4 == 0);
        super::SINK.with(|s| {
            let mut s = s.borrow_mut();
            s.calls += 1;
            if let Some(response) = s.response {
                return response;
            }
            if s.calls % 3 == 0 {
                return 0;
            }
            let n = len.min(700) as usize;
            s.pcm
                .extend_from_slice(unsafe { std::slice::from_raw_parts(arg as *const u8, n) });
            s.response = s.after_first_write;
            n as u32
        })
    }
}

fn wav(rate: u32, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
    let mut w = b"RIFF\0\0\0\0WAVEJUNK\x01\0\0\0!\0fmt \x10\0\0\0\x01\0".to_vec();
    let stride = channels * (bits / 8);
    w.extend(channels.to_le_bytes());
    w.extend(rate.to_le_bytes());
    w.extend((rate * stride as u32).to_le_bytes());
    w.extend(stride.to_le_bytes());
    w.extend(bits.to_le_bytes());
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    let len = (w.len() - 8) as u32;
    w[4..8].copy_from_slice(&len.to_le_bytes());
    w
}

#[test]
fn native_pcm_survives_partial_writes_and_multiple_ring_wraps() {
    let pcm: Vec<u8> = (0..400_000).map(|i| (i * 13 + i / 1024) as u8).collect();
    audio::play_wav(&wav(48000, 2, 16, &pcm)).unwrap();
    SINK.with(|s| {
        assert_eq!(s.borrow().pcm, pcm);
        assert!(s.borrow().elapsed > 0);
    });
}

#[test]
fn interpolation_preserves_phase_and_duplicates_mono() {
    let pcm: Vec<u8> = (0..8820).map(|i| i as u8).collect();
    audio::play_wav(&wav(22050, 1, 8, &pcm)).unwrap();
    SINK.with(|s| {
        let s = s.borrow();
        assert_eq!(s.pcm.len(), 19200 * 4);
        for (i, frame) in s.pcm.chunks_exact(4).enumerate() {
            let t = i as f64 * 22050.0 / 48000.0;
            let a = pcm[t as usize] as f64;
            let b = pcm[(t as usize + 1).min(pcm.len() - 1)] as f64;
            let expected = ((a + (b - a) * t.fract() - 128.) * 256.) as i32;
            let actual = i16::from_le_bytes([frame[0], frame[1]]) as i32;
            assert_eq!(frame[..2], frame[2..]);
            assert!((actual - expected).abs() <= 1, "frame {i}");
        }
    });
}

#[test]
fn stereo_extremes_interpolate_without_overflow() {
    let pcm = [0, 128, 255, 127, 255, 127, 0, 128];
    audio::play_wav(&wav(24000, 2, 16, &pcm)).unwrap();
    SINK.with(|s| {
        let s = s.borrow();
        assert_eq!(s.pcm[..4], pcm[..4]);
        assert_eq!(s.pcm[4..8], [0; 4]);
        assert_eq!(s.pcm[8..12], pcm[4..]);
        assert_eq!(s.pcm[12..16], pcm[4..]);
    });
}

#[test]
fn broken_pcm_never_reaches_driver() {
    let mut truncated = wav(48000, 2, 16, &[0; 8]);
    truncated.pop();
    for invalid in [
        truncated,
        wav(48000, 2, 16, &[0; 7]),
        wav(0, 2, 16, &[0; 4]),
        wav(44100, 3, 8, &[0; 6]),
        wav(48000, 1, 24, &[0; 3]),
    ] {
        assert_eq!(audio::try_play_wav(&invalid), Ok(false));
        assert!(audio::play_wav(&invalid).is_err());
    }
    assert_eq!(audio::play_wav(b""), Err("WAV too short"));
    assert_eq!(audio::try_play_wav(b""), Ok(false));
    SINK.with(|s| assert_eq!(s.borrow().calls, 0));
}

#[test]
fn accepted_wav_never_requests_fallback_after_output_starts() {
    // Both inputs produce 256 stereo frames with sample value 256.
    let pcm = [0, 1, 0, 1].repeat(256);
    for input in [wav(48000, 2, 16, &pcm), wav(24000, 1, 8, &[129; 128])] {
        SINK.with(|s| *s.borrow_mut() = Sink::default());
        assert_eq!(audio::try_play_wav(&input), Ok(true));
        SINK.with(|s| assert_eq!(s.borrow().pcm, pcm));

        for legacy in [false, true] {
            SINK.with(|s| {
                *s.borrow_mut() = Sink {
                    after_first_write: Some(0),
                    ..Sink::default()
                };
            });
            if legacy {
                assert_eq!(audio::play_wav(&input), Err("Audio output stalled"));
            } else {
                assert_eq!(audio::try_play_wav(&input), Err("Audio output stalled"));
            }
            SINK.with(|s| {
                let s = s.borrow();
                assert_eq!(s.pcm, pcm[..700]);
                assert_eq!(s.elapsed, 2000);
            });
        }
    }
}

#[test]
fn stalled_output_times_out_even_at_clock_wrap() {
    SINK.with(|s| {
        let mut s = s.borrow_mut();
        s.elapsed = u32::MAX - 999;
        s.response = Some(0);
    });
    let result = audio::play_wav(&wav(48000, 2, 16, &[0; 4]));
    assert_eq!(result, Err("Audio output stalled"));
    assert_eq!(sys::uptime_ms(), 1000);
}

#[test]
fn invalid_driver_counts_do_not_skip_samples() {
    for invalid in [1, 8, u32::MAX] {
        SINK.with(|s| s.borrow_mut().response = Some(invalid));
        assert!(audio::play_wav(&wav(48000, 2, 16, &[0; 4])).is_err());
    }
}

#[test]
fn invalid_count_after_partial_output_is_a_playback_error() {
    let pcm = [1, 0, 2, 0].repeat(256);
    let input = wav(48000, 2, 16, &pcm);
    for invalid in [1, 328, u32::MAX] {
        SINK.with(|s| {
            *s.borrow_mut() = Sink {
                after_first_write: Some(invalid),
                ..Sink::default()
            };
        });
        assert_eq!(audio::try_play_wav(&input), Err("Invalid audio write result"));
        SINK.with(|s| assert_eq!(s.borrow().pcm, pcm[..700]));
    }
}
