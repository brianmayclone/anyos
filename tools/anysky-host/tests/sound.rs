//! What is heard, as numbers.

use libanysky::play::ears::spot;
use libanysky::rules::kinds::{self, Kind};
use libanysky::sound::{Effect, Scene, Sound, Spot, Tune, SPOTS, TUNES};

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
    s.place(Scene { steam: 1.0, wheels: 1.0, hum: 1.0, wind: 1.0, storm: 1.0, stream: 1.0, train: 1.0, pace: 1.3, signal: true, spot: Some(Spot::Tavern), busy: true, ..Scene::default() });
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

fn plays(tune: Tune, seed: u32) -> Sound {
    let mut s = Sound::default();
    s.seed(seed);
    s.volume(0.0, 1.0);
    s.place(Scene { tune, ..Scene::default() });
    s
}

#[test]
fn the_music_goes_on_and_rests() {
    let mut wrong = Vec::new();
    for tune in TUNES {
        let mut s = plays(tune, 9);
        let loud: Vec<f64> = (0..240).map(|_| mean(&seconds(&mut s, 1.0))).collect();
        let on = loud.iter().filter(|l| **l > 60.0).count();
        let all = (loud.iter().map(|l| l * l).sum::<f64>() / 240.0).sqrt();
        println!("{tune:?}: {on} of 240 seconds, mean {all:.0}");
        assert!((130..240).contains(&on), "{tune:?}: {on} of 240 seconds");
        // No isle is much louder than another. An ear hears deep tones less,
        // so `loud` in the styles was set by a curve of hearing, not by this.
        if !(2500.0..5200.0).contains(&all) {
            wrong.push(tune);
        }
    }
    assert!(wrong.is_empty(), "too loud or too quiet: {wrong:?}");
}

#[test]
fn pieces_and_isles_differ() {
    let begin = |tune, seed| seconds(&mut plays(tune, seed), 12.0);
    for tune in TUNES {
        assert!(begin(tune, 1) == begin(tune, 1) && begin(tune, 1) != begin(tune, 2), "{tune:?}");
    }
}

#[test]
fn from_isle_to_isle_the_music_fades() {
    for (from, to) in [(Tune::Home, Tune::Storm), (Tune::Title, Tune::Home), (Tune::Launch, Tune::Orbit)] {
        let mut s = plays(from, 4);
        seconds(&mut s, 20.0);
        let before = mean(&seconds(&mut s, 2.0));
        s.place(Scene { tune: to, ..Scene::default() });
        let away: Vec<f64> = (0..6).map(|_| mean(&seconds(&mut s, 0.25))).collect();
        assert!(before > 200.0 && away[5] < before * 0.15, "{from:?}: {before} then {away:?}");
        let jump = seconds(&mut s, 0.5).windows(3).map(|w| (i32::from(w[2]) - i32::from(w[0])).abs()).max().unwrap();
        assert!(jump < 4000, "{jump}");
        let after = mean(&seconds(&mut s, 12.0));
        assert!(after > 200.0, "{to:?}: {after}");
    }
}

#[test]
fn every_building_has_its_own_noises() {
    for k in kinds::ALL {
        spot(k);
    }
    assert_eq!(spot(Kind::Tavern), Spot::Tavern);
    let mut wrong = Vec::new();
    for at in SPOTS {
        assert!(kinds::ALL.iter().any(|k| spot(*k) == at), "nobody hears {at:?}");
        let mut s = Sound::default();
        s.volume(1.0, 0.0);
        seconds(&mut s, 1.0);
        s.place(Scene { spot: Some(at), busy: true, ..Scene::default() });
        seconds(&mut s, 1.0);
        let all = seconds(&mut s, 25.0);
        let most = all.iter().map(|v| v.unsigned_abs()).max().unwrap();
        println!("{at:?}: mean {:.0}, most {most}", mean(&all));
        if !(500.0..5200.0).contains(&mean(&all)) || most > 27_500 {
            wrong.push(at);
        }
        // A machine that stands is quieter, and nothing stays afterwards.
        s.place(Scene { spot: Some(at), busy: false, ..Scene::default() });
        seconds(&mut s, 4.0);
        assert!(mean(&seconds(&mut s, 4.0)) < mean(&all) * 0.6, "{at:?}");
        s.place(Scene::default());
        seconds(&mut s, 2.0);
        assert!(mean(&seconds(&mut s, 1.0)) < 3.0, "{at:?} stays");
    }
    assert!(wrong.is_empty(), "too loud or too quiet: {wrong:?}");
}

#[test]
fn the_tavern_has_its_own_musician() {
    let mut s = plays(Tune::Home, 3);
    s.volume(1.0, 1.0);
    seconds(&mut s, 15.0);
    let scene = Scene { spot: Some(Spot::Tavern), busy: true, ..Scene::default() };
    s.place(scene);
    seconds(&mut s, 2.0);
    let both = seconds(&mut s, 5.0);
    s.volume(1.0, 0.0);
    seconds(&mut s, 2.0);
    let alone = seconds(&mut s, 5.0);
    let (a, b) = (mean(&both), mean(&alone));
    assert!(a < b * 1.6 && b < a * 1.6, "{a} and {b}");
}

#[test]
fn the_airship_comes_up_to_speed_and_goes() {
    let mut s = Sound::default();
    s.volume(1.0, 0.0);
    seconds(&mut s, 1.0);
    let ship = |ship, drive| Scene { ship, drive, ..Scene::default() };
    s.place(ship(1.0, 1.0));
    seconds(&mut s, 1.5);
    let fast = seconds(&mut s, 4.0);
    let most = fast.iter().map(|v| v.unsigned_abs()).max().unwrap();
    println!("airship: mean {:.0}, most {most}", mean(&fast));
    assert!((1500.0..6000.0).contains(&mean(&fast)) && most < 28_000);
    s.place(ship(1.0, 0.2));
    seconds(&mut s, 3.0);
    assert!(mean(&seconds(&mut s, 4.0)) < mean(&fast) * 0.9);
    s.place(Scene::default());
    seconds(&mut s, 3.0);
    assert!(mean(&seconds(&mut s, 1.0)) < 3.0);
}
