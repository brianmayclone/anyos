//! Running in Forger. Run: sh tests/graphics/forger_host.sh

#[path = "../../apps/forger/src/gait.rs"]
mod gait;
use gait::Gait;

#[test]
fn two_quick_taps_start_a_run_until_the_key_is_let_go() {
    let mut g = Gait::default();
    g.press(false, 1000);
    assert!(!g.fast);
    g.release();
    g.press(false, 1200);
    assert!(g.fast);
    // The held key repeats.
    g.press(true, 1230);
    assert!(g.fast);
    g.release();
    assert!(!g.fast);
}

#[test]
fn a_held_key_and_slow_taps_only_walk() {
    let mut g = Gait::default();
    g.press(false, 0);
    (1..20).for_each(|i| g.press(true, i * 30));
    assert!(!g.fast);
    g.release();
    g.press(false, 700);
    assert!(!g.fast);
    g.release();
    g.stop();
    g.press(false, 750);
    assert!(!g.fast, "a menu lies between the taps");
}

#[test]
fn the_view_widens_softly_and_comes_back() {
    let mut g = Gait::default();
    g.step(true, 1.0 / 60.0);
    assert!(g.view() > 1.0 && g.view() < 1.02);
    (0..120).for_each(|_| g.step(true, 1.0 / 60.0));
    assert!((g.view() - 1.09).abs() < 0.002);
    (0..120).for_each(|_| g.step(false, 1.0 / 60.0));
    assert!(g.view() < 1.001);
}
