// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/media/surf_preroll.rs -o /tmp/surf-preroll
#[allow(dead_code)]
#[path = "../../apps/videoplayer/src/clock.rs"]
mod clock;
#[path = "../../apps/surf/src/media/preroll.rs"]
mod preroll;
use preroll::{step, Track};

#[test]
fn bounded_interleaving_and_two_way_barrier() {
    for (mut pcm, mut frames) in [(1408usize, 801usize), (1408, 1), (0, 801)] {
        let mut turns = 0;
        loop {
            turns += 1;
            let ready = step(
                || 1,
                |track| match track {
                    Track::Audio => {
                        pcm = pcm.saturating_sub(8);
                        Ok(pcm == 0)
                    }
                    Track::Video => {
                        frames = frames.saturating_sub(4);
                        Ok(frames == 0)
                    }
                },
            )
            .unwrap();
            assert_eq!(ready, pcm == 0 && frames == 0);
            if ready {
                break;
            }
            assert!(turns < 26);
        }
        assert!(matches!(turns, 22 | 26));
    }
}

#[test]
fn limited_by_time_even_on_counter_wrap() {
    let mut ms = u32::MAX - 2;
    let mut turns = 0;
    assert!(!step(
        || {
            ms = ms.wrapping_add(1);
            ms
        },
        |_| {
            turns += 1;
            Ok(false)
        }
    )
    .unwrap());
    assert_eq!(turns, 6);
    assert!(step(|| 0, |_| Err(())).is_err());
}

#[test]
fn picture_waits_without_advancing_while_audio_trims_preroll() {
    for paused in [true, false] {
        let mut clock = clock::Playback::new(25000, 60000);
        clock.seek(32000);
        clock.set_playing(0, false);
        let mut pcm_remaining = 1408usize;
        let mut decoded = 0;
        for i in 1..=22 {
            let ready = step(
                || i * 8,
                |track| match track {
                    Track::Audio => {
                        pcm_remaining = pcm_remaining.saturating_sub(8);
                        Ok(pcm_remaining == 0)
                    }
                    Track::Video => {
                        if !clock.visible() {
                            clock.tick(i * 8, |_| {
                                decoded += 1;
                                Ok(Some(32000))
                            })?;
                        }
                        Ok(clock.visible())
                    }
                },
            )
            .unwrap();
            assert_eq!(ready, i == 22);
            assert_eq!(decoded, 1);
            assert_eq!(clock.position, 32000);
        }
        clock.set_playing(176, !paused);
        assert_eq!(clock.position, 32000);
        clock.tick(184, |_| Ok(Some(32040))).unwrap();
        assert_eq!(clock.position, if paused { 32000 } else { 32008 });
    }
}
