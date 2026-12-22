#[path = "../../system/compositor/compositor/src/desktop/motion.rs"]
mod motion;
use motion::{fade, funnel, FrameBudget, DURATION_MS, ROWS};

#[test]
fn warm_up_and_recover_with_hysteresis() {
    let mut b = FrameBudget::default();
    for _ in 0..40 {
        b.sample(None, 1, false);
    }
    assert!(!b.enabled());
    for _ in 0..4 {
        b.sample(Some(4_000), 7, false);
    }
    assert!(b.enabled());
    b.sample(Some(14_000), 17, true);
    assert!(b.enabled());
    b.sample(Some(17_000), 17, true);
    assert!(!b.enabled());
    for _ in 0..11 {
        b.sample(Some(6_000), 7, false);
    }
    assert!(!b.enabled());
    b.sample(Some(4_000), 5, false);
    assert!(b.enabled());
    b.sample(None, 2, true);
    assert!(!b.enabled());
}

#[test]
fn one_stall_stops_motion_even_if_gpu_is_fast() {
    let mut b = FrameBudget::default();
    for _ in 0..4 {
        b.sample(Some(2_000), 6, false);
    }
    assert!(b.enabled());
    b.sample(Some(3_000), 30, true);
    assert!(!b.enabled());
}

#[test]
fn rows_are_ordered_and_bound_the_texture_at_every_step() {
    let bounds = [-95., 185., 777., 512.];
    for dock in [[512., 765.], [3., 384.], [1021., 384.]] {
        for ms in 0..=DURATION_MS {
            let frame = funnel(bounds, dock, ms as f32 / DURATION_MS as f32);
            assert_eq!(frame[0][3], 0.);
            assert_eq!(frame[ROWS - 1][3], 1.);
            assert!(frame.iter().all(|r| r[0] < r[1]));
            assert!(frame
                .windows(2)
                .all(|p| p[0][2] < p[1][2] && p[0][3] < p[1][3]));
            if ms == 0 {
                assert_eq!(frame[0], [-95., 682., 185., 0.]);
                assert_eq!(frame[ROWS - 1], [-95., 682., 697., 1.]);
            } else if ms == DURATION_MS {
                assert_eq!(frame[0], [dock[0] - 2., dock[0] + 2., dock[1], 0.]);
            }
        }
    }
}

#[test]
fn controls_use_frame_cost_and_respect_the_user_override() {
    let mut b = FrameBudget::default();
    for _ in 0..2 { b.sample(Some(21_000), 1, false); }
    assert!(b.controls_enabled());
    b.sample(Some(23_000), 2, false);
    assert!(!b.controls_enabled());
    b.set_mode(2);
    assert!(b.controls_enabled());
    b.set_mode(0);
    for _ in 0..23 { b.sample(None, 8, false); }
    assert!(!b.controls_enabled());
    b.sample(None, 8, false);
    assert!(b.controls_enabled());
    b.set_mode(1);
    for _ in 0..30 { b.sample(Some(1_000), 2, false); }
    assert!(!b.controls_enabled() && !b.enabled());
    b.set_mode(0);
    assert!(b.controls_enabled());
    for _ in 0..3 { b.sample(None, 32, false); }
    assert!(!b.controls_enabled());
}

#[test]
fn fades_run_monotonically_between_hidden_and_resting() {
    for entering in [true, false] {
        let mut last = fade(0, 180, 10, entering);
        assert_eq!(last, if entering { (0, 10) } else { (255, 0) });
        for ms in 1..=200 {
            let next = fade(ms, 180, 10, entering);
            assert_eq!(next.0 >= last.0, entering || next.0 == last.0);
            assert!((0..=10).contains(&next.1));
            last = next;
        }
        assert_eq!(last, if entering { (255, 0) } else { (0, 10) });
    }
}
