//! rustc --edition 2021 -O --test tests/audio/synth.rs
#[path = "../../libs/libsynth/src/lib.rs"]
#[allow(special_module_name)]
mod lib;
extern crate alloc;
use lib::*;

fn play(m: &mut Mixer, seconds: f32) -> Vec<i16> {
    let mut out = vec![0i16; (seconds * RATE as f32) as usize * 2];
    m.render(&mut out);
    out
}

fn loud(samples: &[i16], side: usize) -> f32 {
    let one: Vec<f32> = samples.iter().skip(side).step_by(2).map(|&s| s as f32).collect();
    (one.iter().map(|s| s * s).sum::<f32>() / one.len() as f32).sqrt()
}

#[test]
fn a_sine_has_its_pitch_and_ends() {
    let mut m = Mixer::new(1);
    m.play(&[Layer::tone(Wave::Sine, 440.0, 440.0, 1.0, 0.5)], Place::HERE);
    let out = play(&mut m, 0.5);
    let ups = out.chunks_exact(2).map(|p| p[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
    assert!((218..=222).contains(&ups), "{ups}");
    play(&mut m, 0.6);
    assert!(m.silent());
    assert!(play(&mut m, 0.1).iter().all(|&s| s == 0));
}

#[test]
fn sides_volume_delay_and_speed() {
    let sound = [Layer::noise(200.0, 4000.0, 0.2, 0.6).after(0.1)];
    let mut m = Mixer::new(2);
    m.play(&sound, Place { volume: 1.0, side: 1.0, speed: 1.0 });
    let early = play(&mut m, 0.09);
    assert_eq!(loud(&early, 0) + loud(&early, 1), 0.0);
    let out = play(&mut m, 0.1);
    assert!(loud(&out, 1) > loud(&out, 0) * 2.0 && loud(&out, 1) > 300.0);
    m.play(&sound, Place { volume: 1.0, side: 0.0, speed: 2.0 });
    play(&mut m, 0.2);
    assert!(m.silent());
}

#[test]
fn many_loud_sounds_neither_wrap_nor_grow() {
    let mut m = Mixer::new(3);
    for _ in 0..500 {
        m.play(&[Layer::tone(Wave::Square, 90.0, 60.0, 0.5, 3.0), Layer::noise(20.0, 9000.0, 0.5, 3.0)], Place::HERE);
    }
    m.play(&[Layer::noise(1.0, 2.0, f32::NAN, f32::NAN)], Place::HERE);
    let out = play(&mut m, 0.3);
    let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap();
    assert!(peak > 20_000 && peak <= 32_000, "{peak}");
}

#[test]
fn ambience_swells_and_goes_away() {
    let rain = Ambience { band: (400.0, 7000.0), waves: (0.2, 0.3) };
    let mut m = Mixer::new(4);
    m.ambience(0, rain, 0.5, 0.0);
    let begin = play(&mut m, 0.02);
    let later = play(&mut m, 1.0);
    assert!(loud(&later[48_000..], 0) > loud(&begin, 0) * 4.0);
    m.ambience(0, rain, 0.0, 0.0);
    play(&mut m, 3.0);
    assert!(m.silent());
    m.ambience(99, rain, 1.0, 0.0);
}

#[test]
fn speech_is_heard_as_it_is_and_others_step_back() {
    let mut m = Mixer::new(3);
    m.speech.begin();
    m.speech.add((0..4800).map(|i| if i % 2 == 0 { 9000 } else { -9000 }));
    m.speech.more = false;
    m.speech.volume = 0.5;
    let out = play(&mut m, 0.05);
    assert_eq!((out[0], out[1], out[2]), (4500, 4500, -4500));
    assert!(m.speech.speaks() && !m.silent());
    play(&mut m, 0.1);
    assert!(!m.speech.speaks());
    let noise = Ambience { band: (100.0, 4000.0), waves: (0.1, 0.0) };
    m.ambience(0, noise, 0.5, 0.0);
    play(&mut m, 3.0);
    let before = loud(&play(&mut m, 0.5), 0);
    m.speech.begin();
    m.speech.add((0..RATE * 2).map(|_| 0));
    play(&mut m, 1.0);
    let during = loud(&play(&mut m, 0.5), 0);
    m.speech.hush();
    play(&mut m, 1.0);
    let after = loud(&play(&mut m, 0.5), 0);
    assert!(during < before * 0.55 && after > before * 0.85, "{before} {during} {after}");
}

#[test]
fn speech_waits_and_falls_silent() {
    let mut m = Mixer::new(4);
    m.speech.begin();
    m.speech.add((0..RATE).map(|_| 8000));
    play(&mut m, 0.1);
    m.speech.held = true;
    let left = m.speech.left();
    assert!(play(&mut m, 0.2).iter().all(|&s| s == 0) && m.speech.left() == left);
    m.speech.held = false;
    assert!(loud(&play(&mut m, 0.1), 0) > 7000.0);
    m.speech.hush();
    play(&mut m, 0.05);
    assert_eq!(m.speech.left(), 0);
    m.speech.add((0..100).map(|_| 8000));
    assert!(!m.speech.speaks() && play(&mut m, 0.1).iter().all(|&s| s == 0));
}

#[test]
fn stereo_crossfade_is_eight_seconds_and_speech_ducks_both_sides() {
    let mut m = Mixer::new(1);
    m.music.volume = 1.0;
    m.music.select(Some(0));
    m.music.add(0, &[8192, 0].repeat(16 * RATE as usize));
    let up = play(&mut m, 8.0);
    assert_eq!(up[0], 0);
    assert_eq!(&up[up.len()-2..], &[6400, 0]);
    m.music.select(Some(1));
    m.music.add(1, &[0, -8192].repeat(11 * RATE as usize));
    let middle = play(&mut m, 4.0);
    let at = &middle[middle.len()-2..];
    assert!(at[0] > 3500 && at[0] < 3600 && at[0] == -at[1]);
    m.speech.begin();
    m.speech.add((0..RATE).map(|_| 0));
    let quiet = play(&mut m, 0.5);
    assert!(quiet[quiet.len()-2] < 1800 && quiet[quiet.len()-1] > -1800);
    m.speech.more = false;
    let done = play(&mut m, 3.5);
    assert!(!m.music.active(0) && m.music.active(1));
    assert_eq!(done[done.len()-2], 0);
    assert!(done[done.len()-1] < -6350);
    m.music.select(None);
    play(&mut m, 8.0);
    assert!(m.silent());
    m.music.select(Some(1));
    m.music.add(1, &[100, -100]);
    m.music.stop();
    assert!(m.silent() && m.music.left(1) == 0);
}

#[test]
fn the_queue_covers_slow_pictures_and_recovers() {
    assert_eq!(lookahead(4800, 16), 4800);
    assert_eq!(lookahead(4800, 500), 32000);
    let mut frames = lookahead(32000, u32::MAX);
    assert_eq!(frames, 48000);
    for _ in 0..20 {
        frames = lookahead(frames, 16);
    }
    assert_eq!(frames, 4800);
}
