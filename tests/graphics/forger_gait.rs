//! Running in Forger. Run: sh tests/graphics/forger_host.sh

#[path = "../../libs/libforger/src/gait.rs"]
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

#[path = "../../apps/forger/src/render/footing.rs"]
mod footing;
extern crate alloc;
use footing::{Footing, Walker};

#[test]
fn who_stops_puts_the_feet_down() {
    let mut f = Footing::default();
    let (helper, player) = (Walker::Creature(4), Walker::Person(4));
    let mut stride = 0.0;
    for t in 0..60 {
        stride += 0.03;
        f.swing(helper, stride, t * 16);
        // Somebody else with the same number stands.
        assert_eq!(f.swing(player, 2.0, t * 16), 0.0);
    }
    assert_eq!(f.swing(helper, stride, 960), 1.0);
    let after: Vec<f32> = (61..90).map(|t| f.swing(helper, stride, t * 16)).collect();
    assert!(after.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.1), "{after:?}");
    assert_eq!(after.last(), Some(&0.0));
    f.sweep(9000);
    assert_eq!(f.swing(helper, 7.0, 9000), 0.0);
}
