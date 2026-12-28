//! The rockets of the feast in Forger. Run: sh tests/graphics/forger_host.sh
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/render/fireworks.rs"]
mod fireworks;
#[path = "../../libs/libforger/src/math.rs"]
mod math;

use fireworks::Fireworks;

#[test]
fn rockets_rise_burst_and_sink() {
    let mut f = Fireworks::new(7);
    let (mut bangs, mut most, mut highest) = (Vec::new(), 0, 0.0f32);
    for _ in 0..1800 {
        f.step(Some([0.0, 70.0, 0.0]), [1.0, 0.0], 1.0 / 60.0);
        bangs.extend(f.bangs.iter().copied());
        most = most.max(f.sparks.len());
        highest = f.sparks.iter().fold(highest, |h, s| h.max(s.pos[1]));
        assert!(f.sparks.iter().all(|s| (0.0..=1.0).contains(&s.glow()) && s.pos.iter().all(|v| v.is_finite())));
    }
    println!("{} bangs, at most {most} sparks, up to {highest}", bangs.len());
    assert!(bangs.len() > 12 && most < 1400);
    assert!(bangs.iter().all(|b| (85.0..115.0).contains(&b[1])), "{bangs:?}");
    // Nobody celebrates any more: the last ones go out.
    (0..300).for_each(|_| f.step(None, [0.0; 2], 1.0 / 60.0));
    assert!(f.sparks.is_empty());
}
