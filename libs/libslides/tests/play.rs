// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Shapes that come and go during the show.

use std::rc::Rc;

use libslides::change::WHOLE;
use libslides::layer::Layer;
use libslides::play::Script;
use libslides::{Build, Effect, Part, Shape, Slide, Start, Way};

fn build(shape: u32, part: Part, start: Start, delay: u32, time: u32) -> Build {
    Build { shape, paragraph: None, part, effect: Effect::Fade { black: false }, start, delay, time }
}

fn slide(builds: Vec<Build>) -> Slide {
    let shapes = (1..=3).map(|id| Rc::new(Shape { id, ..Default::default() })).collect();
    Slide { shapes, builds, ..Default::default() }
}

#[test]
fn clicks_gather_what_runs_together() {
    let script = Script::new(&slide(vec![
        build(1, Part::In, Start::Click, 0, 500),
        build(2, Part::In, Start::With, 100, 1000),
        build(3, Part::In, Start::After, 50, 200),
        build(1, Part::Out, Start::Click, 10, 300),
    ]));
    let at: Vec<Vec<u32>> = script.clicks.iter().map(|c| c.iter().map(|c| c.at).collect()).collect();
    assert_eq!(at, [vec![0, 100, 1150], vec![10]]);
    assert_eq!((script.time(0), script.time(1), script.time(2)), (1350, 310, 0));
    assert!(!script.by_itself);
    assert_eq!(script.clicks[0][1].step(99), None);
    assert_eq!(script.clicks[0][1].step(1100), Some(WHOLE));
}

#[test]
fn shapes_are_hidden_until_they_come_and_after_they_go() {
    let script = Script::new(&slide(vec![
        build(1, Part::In, Start::After, 0, 1),
        build(1, Part::Stress, Start::Click, 0, 1),
        build(1, Part::Out, Start::Click, 0, 1),
        build(2, Part::Out, Start::With, 0, 1),
    ]));
    assert!(script.by_itself);
    let hidden = |shape| (0..=3).map(|n| script.hides(shape, n)).collect::<Vec<_>>();
    assert_eq!(hidden(1), [true, false, false, true]);
    assert_eq!(hidden(2), [false, false, false, true]);
    assert_eq!(hidden(3), [false; 4]);
}

#[test]
fn shapes_keep_their_order_while_one_moves() {
    let mut slide = slide(vec![build(2, Part::In, Start::Click, 0, 1), build(5, Part::In, Start::Click, 0, 1), build(6, Part::Out, Start::With, 0, 1)]);
    slide.shapes = (1..=8).map(|id| Rc::new(Shape { id, hidden: id == 7, ..Default::default() })).collect();
    let script = Script::new(&slide);
    // 5 is not there yet, 7 never is.
    assert_eq!(script.piles(&slide, 0), [vec![2], vec![3, 4, 6, 8]]);
    assert_eq!(script.piles(&slide, 1), [vec![5], vec![6], vec![8]]);
    assert!(script.piles(&slide, 2).is_empty());
}

#[test]
fn what_cannot_be_played_is_simply_seen() {
    let mut paragraph = build(1, Part::In, Start::Click, 0, 1);
    paragraph.paragraph = Some(0);
    let script = Script::new(&slide(vec![paragraph, build(77, Part::In, Start::Click, 0, 1)]));
    assert_eq!(script, Script::default());
}

/// A box of 2 by 2 points, half of it clear, in a picture of 6 by 6.
fn layer() -> Layer {
    let (mut black, mut white) = (vec![0xFF00_0000u32; 36], vec![0xFFFF_FFFFu32; 36]);
    for n in [14, 20] {
        (black[n], white[n]) = (0xFFFF_0000, 0xFFFF_0000);
        (black[n + 1], white[n + 1]) = (0xFF80_0000, 0xFFFF_7F7F);
    }
    Layer::cut(&black, &white, 6).unwrap()
}

fn drawn(effect: Effect, part: Part, step: u32) -> Vec<u32> {
    let mut out = vec![0xFFFF_FFFF; 36];
    layer().put(effect, part, step, &mut out, 6);
    out
}

#[test]
fn a_layer_looks_like_the_shape_itself() {
    let out = drawn(Effect::None, Part::In, WHOLE);
    assert_eq!(out[14], 0xFFFF_0000);
    let half = out[15];
    assert!(half >> 16 & 255 >= 0xFE && (half & 255).abs_diff(0x7F) <= 1, "{half:x}");
    assert_eq!(out.iter().filter(|p| **p != 0xFFFF_FFFF).count(), 4);
    assert_eq!(Layer::cut(&[0xFF00_0000], &[0xFFFF_FFFF], 1), None);
}

#[test]
fn every_build_begins_and_ends_right() {
    let (without, with) = (vec![0xFFFF_FFFFu32; 36], drawn(Effect::None, Part::In, WHOLE));
    let ways = [Way::Left, Way::Right, Way::Up, Way::Down];
    let mut effects = vec![Effect::None, Effect::Fade { black: false }, Effect::Zoom];
    effects.extend(ways.iter().flat_map(|w| [Effect::Wipe(*w), Effect::Fly(*w)]));
    for effect in effects {
        assert_eq!(drawn(effect, Part::In, 0), without, "{effect:?}");
        assert_eq!(drawn(effect, Part::In, WHOLE), with, "{effect:?}");
        assert_eq!(drawn(effect, Part::Out, 0), with, "{effect:?}");
        assert_eq!(drawn(effect, Part::Out, WHOLE), without, "{effect:?}");
        for step in 0..WHOLE {
            [Part::In, Part::Out, Part::Stress].map(|part| drawn(effect, part, step));
        }
    }
    assert_eq!(drawn(Effect::None, Part::Stress, 0), with);
    assert_eq!(drawn(Effect::None, Part::Stress, WHOLE), with);
}

#[test]
fn directions_say_where_shapes_move() {
    let red = |out: Vec<u32>| out.iter().position(|p| *p == 0xFFFF_0000);
    // From the right edge, two of four points are left.
    assert_eq!(red(drawn(Effect::Fly(Way::Left), Part::In, WHOLE / 2)), Some(16));
    assert_eq!(red(drawn(Effect::Fly(Way::Left), Part::Out, WHOLE / 2)), Some(12));
    assert_eq!(red(drawn(Effect::Fly(Way::Down), Part::In, WHOLE / 2)), Some(2));
    // The edge runs to the left: the right half comes first, and it goes first.
    assert_eq!(red(drawn(Effect::Wipe(Way::Left), Part::In, WHOLE / 2)), None);
    assert_eq!(red(drawn(Effect::Wipe(Way::Left), Part::Out, WHOLE / 2)), Some(14));
}
