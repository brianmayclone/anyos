// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Steps between two slides.

use libslides::change::{mix, step, WHOLE};
use libslides::{Effect, Way};

const WAYS: [Way; 4] = [Way::Left, Way::Right, Way::Up, Way::Down];

fn all() -> Vec<Effect> {
    let mut all = vec![Effect::None, Effect::Fade { black: false }, Effect::Fade { black: true }, Effect::Zoom];
    for make in [Effect::Push, Effect::Wipe, Effect::Cover, Effect::Uncover, Effect::Fly] {
        all.extend(WAYS.map(make));
    }
    all
}

/// Two pictures of 4 by 4 points, 1 to 16 and 101 to 116.
fn half(effect: Effect) -> Vec<u32> {
    let (old, new): (Vec<u32>, Vec<u32>) = ((1..=16).collect(), (101..=116).collect());
    let mut out = vec![0; 16];
    mix(effect, WHOLE / 2, &old, &new, &mut out, 4);
    out
}

#[test]
fn every_change_ends_with_the_new_slide_and_moves_begin_with_the_old_one() {
    let old: Vec<u32> = (0..7 * 5).map(|n| 0xFF00_0000 | n * 7).collect();
    let new: Vec<u32> = (0..7 * 5).map(|n| 0xFF80_0000 | n * 5).collect();
    for effect in all() {
        let mut out = vec![0; 35];
        mix(effect, WHOLE, &old, &new, &mut out, 7);
        assert_eq!(out, new, "{effect:?}");
        if effect != Effect::None {
            mix(effect, 0, &old, &new, &mut out, 7);
            assert_eq!(out, old, "{effect:?}");
        }
        // No step leaves the picture, whatever its size.
        for n in 0..WHOLE {
            mix(effect, n, &old, &new, &mut out, 7);
        }
    }
}

#[test]
fn directions_say_where_things_move() {
    assert_eq!(half(Effect::Push(Way::Left))[..4], [3, 4, 101, 102]);
    assert_eq!(half(Effect::Push(Way::Right))[..4], [103, 104, 1, 2]);
    assert_eq!(half(Effect::Wipe(Way::Left))[..4], [1, 2, 103, 104]);
    assert_eq!(half(Effect::Cover(Way::Left))[..4], [1, 2, 101, 102]);
    assert_eq!(half(Effect::Uncover(Way::Left))[..4], [3, 4, 103, 104]);
    let column = |effect| half(effect).into_iter().step_by(4).collect::<Vec<_>>();
    assert_eq!(column(Effect::Push(Way::Up)), [9, 13, 101, 105]);
    assert_eq!(column(Effect::Push(Way::Down)), [109, 113, 1, 5]);
    assert_eq!(column(Effect::Cover(Way::Down)), [109, 113, 9, 13]);
}

#[test]
fn fading_meets_in_the_middle_or_in_black() {
    let mut out = [0];
    mix(Effect::Fade { black: false }, WHOLE / 2, &[0xFF00_0000], &[0xFFFF_FFFF], &mut out, 1);
    assert_eq!(out, [0xFF7F_7F7F]);
    mix(Effect::Fade { black: true }, WHOLE / 2, &[0xFFFF_FFFF], &[0xFFFF_FFFF], &mut out, 1);
    assert_eq!(out, [0xFF00_0000]);
}

#[test]
fn pictures_of_different_sizes_show_the_new_one() {
    let mut out = [0; 4];
    mix(Effect::Zoom, 9, &[1, 2], &[5, 6, 7, 8], &mut out, 2);
    assert_eq!(out, [5, 6, 7, 8]);
}

#[test]
fn nothing_to_draw_is_no_problem() {
    for effect in all() {
        mix(effect, WHOLE / 2, &[], &[], &mut [], 8);
    }
}

#[test]
fn time_runs_forward_and_ends() {
    assert_eq!((step(0, 700), step(350, 700), step(700, 700), step(5, 0)), (0, WHOLE / 2, WHOLE, WHOLE));
    assert!((0..700).all(|n| step(n, 700) <= step(n + 1, 700)));
    assert_eq!(step(u32::MAX - 1, u32::MAX), WHOLE - 1);
}
