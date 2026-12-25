//! What the eye sees sharply, whatever the frame rate.
#[path = "../../apps/forger/src/render/focus.rs"]
mod focus;

use focus::Focus;

fn after(eye: Focus, seen: Option<f32>, ms: u32, rate: u32) -> Focus {
    look(eye, seen, 5000, ms, rate)
}

fn look(mut eye: Focus, seen: Option<f32>, from: u32, ms: u32, rate: u32) -> Focus {
    for i in 0..=ms * rate / 1000 {
        eye.look(seen, from + i * 1000 / rate);
    }
    eye
}

/// How blurred something is.
fn blur(eye: &Focus, z: f32) -> f32 {
    eye.ramps().iter().map(|r| r.at(z)).fold(0.0, f32::max)
}

#[test]
fn only_the_far_distance_is_soft_without_anything_close() {
    let eye = after(Focus::default(), None, 2000, 60);
    assert_eq!(blur(&eye, 60.0), 0.0);
    assert!(blur(&eye, 150.0) > 0.1 && blur(&eye, 1000.0) <= 0.6);
}

#[test]
fn a_close_thing_stays_sharp_and_blurs_what_is_behind() {
    for away in [1.0, 2.5, 4.0] {
        let eye = after(Focus::default(), Some(away), 2000, 60);
        assert_eq!(blur(&eye, away + 1.0), 0.0);
        assert!(blur(&eye, 60.0) > 0.3, "{away}");
    }
    let [near, far] = [1.0, 5.0].map(|away| blur(&after(Focus::default(), Some(away), 2000, 60), 60.0));
    assert!(near > far);
}

#[test]
fn the_eye_needs_the_same_time_at_every_frame_rate() {
    let at = |rate| blur(&look(after(Focus::default(), None, 100, rate), Some(2.0), 5100, 300, rate), 60.0);
    let [slow, fast] = [at(30), at(144)];
    assert!((slow - fast).abs() < 0.08, "{slow} {fast}");
    let still = blur(&after(Focus::default(), Some(2.0), 3000, 60), 60.0);
    assert!(slow < still * 0.95, "not at once");
}
