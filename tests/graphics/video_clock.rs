// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! rustc --edition 2021 --test tests/graphics/video_clock.rs -o /tmp/video-clock
#[path = "../../apps/videoplayer/src/clock.rs"]
mod clock;
use clock::{frame_ms, Playback, Update::*};

#[test]
fn irregular_pts_and_packets_delayed_until_drain() {
    // Program stream with a non-zero start and presentation times supplied
    // by the decoder. The container's estimate ends before delayed pictures.
    let mut p = Playback::new(25_000, 80);
    let mut times = [540, 557, 615, 660].into_iter();
    let mut slots = [0; 2];
    let mut shown = vec![];
    for t in 0..=160 {
        let result = p
            .tick(t, |slot| {
                let frame = times.next();
                slots[slot] = frame.unwrap_or(u64::MAX);
                Ok(frame)
            })
            .unwrap();
        match result {
            Present => shown.push((t, slots[p.front])),
            End => assert_eq!(t, 160),
            Wait => {}
        }
    }
    assert_eq!(shown, [(0, 540), (17, 557), (75, 615), (120, 660)]);
    assert!(p.visible() && p.ended && !p.playing);
    assert_eq!(p.dropped, 0);
}

#[test]
fn no_fractional_frame_rate_drift() {
    for rate in [23_976, 29_970, 59_940] {
        assert_eq!(frame_ms(rate, rate), 1_000_000);
        let mut p = Playback::new(rate, 0);
        let mut idx = 0;
        for t in (0..=60_000).step_by(4) {
            let action = p
                .tick(t, |_| {
                    let pts = frame_ms(idx, rate);
                    idx += 1;
                    Ok(Some(pts))
                })
                .unwrap();
            if action == Present {
                let pts = frame_ms(p.displayed as u32 - 1, rate);
                assert_eq!(p.pts, Some(pts));
                assert!(pts <= t as u64 && (t as u64 - pts) < 4);
            }
        }
        assert_eq!(p.dropped, 0);
    }
}

#[test]
fn single_frame_is_held_before_restart() {
    let mut p = Playback::new(20_000, 0);
    for origin in [0, 60, 120] {
        assert_eq!(p.tick(origin, |_| Ok(Some(0))), Ok(Present));
        assert_eq!(p.tick(origin + 1, |_| Ok(None)), Ok(Wait));
        assert_eq!(p.tick(origin + 49, |_| panic!()), Ok(Wait));
        assert_eq!(p.tick(origin + 50, |_| panic!()), Ok(End));
        assert_eq!(p.tick(origin + 51, |_| panic!()), Ok(Wait));
        p.seek(0);
        p.set_playing(origin + 52, true);
    }
    assert_eq!(p.displayed, 3);
}

#[test]
fn short_ui_jitter_can_catch_up_without_skipping_a_picture() {
    let mut p = Playback::new(30_000, 200);
    let mut times = [0, 33, 67, 100, 133, 167].into_iter();
    for (tick, expected) in [(0, 0), (72, 33), (84, 67), (100, 100)] {
        assert_eq!(p.tick(tick, |_| Ok(times.next())), Ok(Present));
        assert_eq!(p.position, tick as u64);
        assert_eq!(p.pts, Some(expected));
    }
    assert_eq!(p.dropped, 0);
    assert_eq!(p.tick(198, |_| Ok(times.next())), Ok(Present));
    assert_eq!(p.pts, Some(167));
    assert_eq!(p.dropped, 1);
}

#[test]
fn stalled_ui_still_displays_last_frame_and_counts_drops() {
    let mut p = Playback::new(25_000, 160);
    let mut times = [0, 40, 80, 120].into_iter();
    assert_eq!(p.tick(0, |_| Ok(times.next())), Ok(Present));
    assert_eq!(p.tick(500, |_| Ok(times.next())), Ok(Present));
    assert_eq!(p.pts, Some(120));
    assert_eq!(p.dropped, 2);
    assert_eq!(p.displayed, 2);
    assert_eq!(p.tick(539, |_| panic!()), Ok(Wait));
    assert_eq!(p.tick(540, |_| panic!()), Ok(End));
}

#[test]
fn prefetch_does_not_replace_presented_pixels_during_pause_or_wrap() {
    let mut p = Playback::new(25_000, 80);
    let start = u32::MAX - 15;
    assert_eq!(p.tick(start, |_| Ok(Some(0))), Ok(Present));
    let shown = p.front;
    assert_eq!(
        p.tick(start + 5, |slot| {
            assert_ne!(slot, shown);
            Ok(Some(40))
        }),
        Ok(Wait)
    );
    p.set_playing(start + 10, false);
    assert_eq!(p.tick(10_000, |_| panic!()), Ok(Wait));
    assert_eq!(p.position, 10);
    p.set_playing(10_005, true);
    assert_eq!(p.tick(10_034, |_| panic!()), Ok(Wait));
    assert_eq!(p.tick(10_035, |_| panic!()), Ok(Present));
    assert_ne!(p.front, shown);
    let mut p = Playback::new(25_000, 80);
    assert_eq!(p.tick(start, |_| Ok(Some(0))), Ok(Present));
    assert_eq!(p.tick(24, |_| Ok(Some(40))), Ok(Present));
}

#[test]
fn paused_seek_decodes_from_previous_keyframe_without_flashing_preroll() {
    let mut p = Playback::new(25_000, 500);
    p.tick(0, |_| Ok(Some(0))).unwrap();
    p.tick(4, |_| Ok(Some(40))).unwrap();
    p.set_playing(10, false);
    p.seek(365);
    let mut keyframe = (0..12).map(|i| i * 40);
    for t in [40, 55] {
        assert_eq!(p.tick(t, |_| Ok(keyframe.next())), Ok(Wait));
        assert!(!p.visible());
        assert_eq!(p.position, 365);
    }
    assert_eq!(p.tick(81, |_| Ok(keyframe.next())), Ok(Present));
    assert!(p.visible() && !p.playing);
    assert_eq!(p.pts, Some(360));
    assert_eq!(p.tick(1010, |_| panic!()), Ok(Wait));
    p.set_playing(1024, true);
    assert_eq!(p.tick(1059, |_| panic!()), Ok(Present));
    assert_eq!(p.pts, Some(400));
    assert_eq!(p.seek_target(u64::MAX), 499);
    p.seek(0);
    p.set_playing(1060, false);
    assert_eq!(p.tick(1061, |_| Ok(Some(0))), Ok(Present));
    assert_eq!(p.position, 0);
    assert!(!p.playing);
}

#[test]
fn empty_or_damaged_input_does_not_claim_success() {
    assert_eq!(Playback::new(0, 0).tick(1, |_| Ok(None)), Err(()));
    let mut p = Playback::new(0, 0);
    p.tick(1, |_| Ok(Some(0))).unwrap();
    assert_eq!(p.tick(2, |_| Err(())), Err(()));
}

#[test]
fn scaled_image_is_centered_and_leaves_borders_intact() {
    for (sw, sh, w, h, expected) in [
        (1920, 1080, 800, 600, (800, 450)),
        (1080, 1920, 800, 600, (337, 600)),
        (3, 2, 7, 9, (7, 4)),
        (8, 1, 1, 3, (1, 1)),
        (32, 24, 32, 24, (32, 24)),
    ] {
        let (rw, rh) = clock::fit(sw, sh, w, h);
        assert_eq!((rw, rh), expected);
        let src: Vec<_> = (1..=sw * sh).map(|i| i as u32).collect();
        let mut dst = vec![0; w * h];
        let mut cols = vec![0; rw];
        clock::columns(sw, &mut cols);
        clock::scale(&src, sw, &mut dst, w, &cols, rh);
        assert_eq!(dst.iter().filter(|&&p| p != 0).count(), rw * rh);
        let start = (h - rh) / 2 * w + (w - rw) / 2;
        for row in 0..rh {
            let sy = (2 * row + 1) * sh / (2 * rh);
            for col in 0..rw {
                let sx = (2 * col + 1) * sw / (2 * rw);
                assert_eq!(dst[start + row * w + col], src[sy * sw + sx]);
            }
        }
        if (sw, sh) == (w, h) {
            assert_eq!(src, dst);
        }
    }
}

#[test]
fn pending_first_frame_yields_without_starting_clock_or_consuming_slot() {
    use core::task::Poll::*;
    let mut p = Playback::new(25_000, 120);
    let mut calls = 0;
    for now in [10, 1000] {
        assert_eq!(
            p.tick_poll(now, |slot| {
                calls += 1;
                assert_eq!(slot, 1);
                Ok(Pending)
            }),
            Ok(Wait)
        );
        assert!(!p.visible() && !p.ended);
        assert_eq!((p.position, p.front, p.pts, p.displayed), (0, 0, None, 0));
    }
    assert_eq!(calls, 2);
    assert_eq!(p.tick_poll(2000, |_| Ok(Ready(Some(540)))), Ok(Present));
    assert_eq!((p.origin(), p.front, p.pts), (540, 1, Some(0)));
    assert_eq!(p.tick_poll(2010, |_| Ok(Pending)), Ok(Wait));
    assert_eq!((p.position, p.front, p.displayed), (10, 1, 1));
    assert_eq!(p.tick_poll(2040, |_| Ok(Ready(Some(580)))), Ok(Present));
    assert_eq!(p.pts, Some(40));
}

#[test]
fn pending_during_catch_up_presents_the_last_ready_frame() {
    use core::task::Poll::*;
    let mut p = Playback::new(25_000, 120);
    p.tick(0, |_| Ok(Some(0))).unwrap();
    let mut slots = [0; 2];
    let mut frames = [Ready(Some(40)), Ready(Some(80)), Pending].into_iter();
    assert_eq!(
        p.tick_poll(200, |slot| {
            let frame = frames.next().unwrap();
            slots[slot] = match frame {
                Ready(Some(pts)) => pts,
                _ => u64::MAX,
            };
            Ok(frame)
        }),
        Ok(Present)
    );
    assert_eq!(slots[p.front], 80);
    assert_eq!((p.displayed, p.dropped, p.pts), (2, 1, Some(80)));
    assert_eq!(p.tick_poll(201, |_| Ok(Pending)), Ok(Wait));
    assert_eq!(slots[p.front], 80);
    assert_eq!(p.tick_poll(202, |_| Ok(Ready(None))), Ok(Wait));
    assert_eq!(p.tick_poll(240, |_| panic!()), Ok(End));
}

#[test]
fn paused_seek_keeps_preroll_hidden_across_pending() {
    use core::task::Poll::*;
    let mut p = Playback::new(25_000, 200);
    p.tick(0, |_| Ok(Some(0))).unwrap();
    p.set_playing(5, false);
    p.seek(95);
    let mut frames = [Ready(Some(80)), Pending].into_iter();
    assert_eq!(p.tick_poll(20, |_| Ok(frames.next().unwrap())), Ok(Wait));
    assert!(!p.visible());
    let slot = p.front;
    assert_eq!(p.tick_poll(500, |_| Ok(Pending)), Ok(Wait));
    assert_eq!((p.position, p.front, p.displayed), (95, slot, 1));
    assert_eq!(p.tick_poll(800, |_| Ok(Ready(Some(120)))), Ok(Present));
    assert!(p.visible() && !p.playing);
    assert_eq!((p.front, p.pts, p.displayed), (slot, Some(80), 2));
    p.set_playing(900, true);
    assert_eq!(p.tick_poll(925, |_| panic!()), Ok(Present));
    assert_eq!(p.pts, Some(120));
}

#[test]
fn paused_seek_to_zero_supersedes_pending_preroll() {
    use core::task::Poll::*;
    let mut p = Playback::new(25_000, 200);
    let mut pixels = ["initial"; 2];
    assert_eq!(p.tick(0, |_| Ok(Some(540))), Ok(Present));
    p.set_playing(5, false);
    p.seek(95);
    let mut preroll = [Ready(Some(620)), Pending].into_iter();
    assert_eq!(
        p.tick_poll(20, |slot| {
            let frame = preroll.next().unwrap();
            if frame.is_ready() {
                pixels[slot] = "preroll";
            }
            Ok(frame)
        }),
        Ok(Wait)
    );
    assert_eq!(preroll.len(), 0);
    assert!(!p.visible());
    assert_eq!(
        (p.position, p.pts, pixels[p.front]),
        (95, Some(80), "preroll")
    );

    p.seek(0);
    assert!(!p.visible());
    assert_eq!(p.tick_poll(500, |_| Ok(Pending)), Ok(Wait));
    assert!(!p.visible() && !p.playing);
    assert_eq!((p.position, p.pts, p.displayed, p.dropped), (0, None, 1, 0));
    assert_eq!(
        p.tick_poll(800, |slot| {
            pixels[slot] = "restart";
            Ok(Ready(Some(540)))
        }),
        Ok(Present)
    );
    assert!(p.visible() && !p.playing);
    assert_eq!(
        (p.position, p.pts, pixels[p.front]),
        (0, Some(0), "restart")
    );
    assert_eq!(p.tick_poll(1000, |_| panic!()), Ok(Wait));
    assert_eq!((p.position, p.displayed, p.dropped), (0, 2, 0));
}
