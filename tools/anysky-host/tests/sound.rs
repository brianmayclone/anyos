//! What is heard, as numbers.

use libanysky::sound::{Effect, Scene, Sound};

fn seconds(s: &mut Sound, n: f32) -> Vec<i16> {
    let mut out = vec![0; (n * 48_000.0) as usize * 2];
    // In pieces of any size, as the system asks for them.
    for part in out.chunks_mut(1234) {
        s.fill(part);
    }
    out
}
fn mean(d: &[i16]) -> f64 {
    (d.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / d.len() as f64).sqrt()
}

#[test]
fn nothing_is_heard_when_it_is_off() {
    let mut s = Sound::default();
    assert!(s.silent());
    s.play(Effect::Build);
    s.place(Scene { steam: 1.0, storm: 1.0, ..Scene::default() });
    assert!(seconds(&mut s, 1.0).iter().all(|v| *v == 0));
    s.volume(1.0, 1.0);
    assert!(mean(&seconds(&mut s, 2.0)) > 500.0 && !s.silent());
    s.volume(0.0, 0.0);
    seconds(&mut s, 3.0);
    assert!(s.silent());
}

#[test]
fn every_effect_sounds_and_ends() {
    use Effect::*;
    for e in [Click, Build, Lay, Remove, Refuse, Study, Coin, Storm, Horn, Rocket, Whistle, Wish] {
        let mut s = Sound::default();
        s.volume(1.0, 0.0);
        seconds(&mut s, 1.0);
        s.play(e);
        assert!(mean(&seconds(&mut s, 0.5)) > 100.0, "{e:?}");
        seconds(&mut s, 7.0);
        assert!(mean(&seconds(&mut s, 0.5)) < 3.0, "{e:?} never ends");
    }
}

#[test]
fn everything_at_once_does_not_break() {
    let mut s = Sound::default();
    s.volume(1.0, 1.0);
    s.place(Scene { steam: 1.0, wheels: 1.0, hum: 1.0, wind: 1.0, storm: 1.0, stream: 1.0, train: 1.0, pace: 1.3, signal: true, space: false });
    let mut all = Vec::new();
    for _ in 0..20 {
        s.play(Effect::Rocket);
        s.play(Effect::Storm);
        all.extend(seconds(&mut s, 1.0));
    }
    // It bends at the ends but does not stick there, and has no jumps.
    let stuck = all.iter().filter(|v| v.unsigned_abs() > 29_000).count();
    assert!(stuck * 50 < all.len(), "{stuck} of {}", all.len());
    let jump = all.windows(3).map(|w| (i32::from(w[2]) - i32::from(w[0])).abs()).max().unwrap();
    assert!(jump < 30_000, "{jump}");
}

#[test]
fn the_music_goes_on_and_rests() {
    let mut s = Sound::default();
    s.volume(0.0, 1.0);
    let loud: Vec<bool> = (0..180).map(|_| mean(&seconds(&mut s, 1.0)) > 60.0).collect();
    let on = loud.iter().filter(|l| **l).count();
    assert!((90..175).contains(&on), "{on} of 180 seconds");
}
