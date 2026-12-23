//! Host tests for the run-out of scrolled views.
#[path = "../libs/libanyui/src/glide.rs"]
mod glide;
use glide::Glide;

/// The way of evenly spaced notches when the view is painted every `frame` ms.
fn way(notches: i32, spacing: u32, frame: u32) -> i32 {
    let mut glide = Glide::default();
    let start = u32::MAX - 100; // the clock may wrap around
    let (mut now, mut sent, mut total) = (0, 0, 0);
    while sent < notches.abs() || glide.active() {
        while sent < notches.abs() && now >= sent as u32 * spacing {
            glide.push(notches.signum(), start.wrapping_add(now));
            sent += 1;
        }
        now += frame;
        total += glide.advance(start.wrapping_add(now));
        assert!(now < 20_000, "never stops");
    }
    total
}

#[test]
fn the_way_does_not_depend_on_the_frame_rate() {
    for notches in [1, 3, -1, -3] {
        let expected = way(notches, 48, 16);
        assert!((100..160).contains(&(expected / notches)), "{expected}");
        for frame in [1, 2, 4, 8, 12, 24, 48] {
            let way = way(notches, 48, frame);
            assert!((way - expected).abs() <= 4, "{notches} notches, {frame} ms: {way}, {expected}");
        }
    }
}

#[test]
fn both_directions_move_equally_far() {
    for notches in [1, 5, 12] {
        assert_eq!(way(notches, 50, 16), -way(-notches, 50, 16));
    }
}

#[test]
fn a_notch_against_the_movement_turns_at_once() {
    let mut glide = Glide::default();
    glide.push(5, 0);
    assert!(glide.advance(16) > 0);
    glide.push(-1, 16);
    assert!(glide.advance(32) < 0);
}
