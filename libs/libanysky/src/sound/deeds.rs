//! Small noises that spots are made of: words, glasses, hammers, birds.

use alloc::vec::Vec;

use super::voice::{Dice, Voice, Wave::*};

type Out<'a> = &'a mut Vec<Voice>;

/// Pitches of the mouth for a, e, i, o, u and what lies between them.
const MOUTHS: [[f32; 2]; 7] = [[730.0, 1150.0], [530.0, 1750.0], [320.0, 2200.0], [500.0, 900.0], [340.0, 780.0], [620.0, 1450.0], [440.0, 1350.0]];

fn v(wave: super::voice::Wave, pitch: f32, loud: f32, long: f32, wait: f32) -> Voice {
    Voice::new(wave, pitch, loud, long, wait)
}
fn side(d: &mut Dice) -> f32 {
    d.between(-0.8, 0.8)
}

/// Somebody says a few words from anywhere in the room.
pub fn say(d: &mut Dice, out: Out, pitch: f32, loud: f32) {
    let (place, pace) = (side(d), d.between(0.13, 0.19));
    let n = 3 + d.of(7);
    let mut at = 0.0;
    for i in 0..n {
        // The voice falls towards the end of what it says.
        let f = pitch * (1.10 - 0.22 * i as f32 / n as f32) * d.between(0.94, 1.08);
        let long = pace * d.between(0.8, 1.5);
        if d.next() < 0.45 {
            out.push(v(Hiss, d.between(1800.0, 3400.0), loud * 0.25, 0.05, at).side(place));
        }
        let mouth = MOUTHS[d.of(MOUTHS.len())];
        out.push(v(Talk, f, loud * d.between(0.7, 1.1), long, at + 0.02).swell(0.03).slide(-0.3).mouth(mouth).side(place));
        at += long * 0.92 + if d.next() < 0.18 { 0.14 } else { 0.0 };
    }
}
pub fn chat(d: &mut Dice, _: u32, out: Out) {
    let pitch = if d.next() < 0.5 { d.between(95.0, 135.0) } else { d.between(170.0, 230.0) };
    let loud = d.between(0.05, 0.13);
    say(d, out, pitch, loud);
}
pub fn murmur(d: &mut Dice, _: u32, out: Out) {
    let pitch = d.between(90.0, 190.0);
    say(d, out, pitch, 0.045);
}
pub fn laugh(d: &mut Dice, _: u32, out: Out) {
    let (pitch, place) = (d.between(130.0, 270.0), side(d));
    for i in 0..4 + d.of(4) {
        let at = i as f32 * 0.155;
        out.push(v(Hiss, 1500.0, 0.03, 0.06, at).side(place));
        out.push(v(Talk, pitch * (1.3 - 0.07 * i as f32), 0.13 - 0.012 * i as f32, 0.12, at + 0.03).swell(0.02).slide(-0.8).mouth(MOUTHS[0]).side(place));
    }
}
/// A call across the yard.
pub fn call(d: &mut Dice, _: u32, out: Out) {
    let (pitch, place) = (d.between(150.0, 210.0), side(d));
    out.push(v(Talk, pitch, 0.10, 0.22, 0.0).swell(0.04).mouth(MOUTHS[3]).side(place));
    out.push(v(Talk, pitch * 1.3, 0.11, 0.55, 0.22).swell(0.05).slide(-0.35).mouth(MOUTHS[0]).side(place));
}
/// Someone at a loudspeaker, thin and between two crackles.
pub fn speaker(d: &mut Dice, _: u32, out: Out) {
    out.push(v(Bell, 660.0, 0.07, 0.8, 0.0));
    out.push(v(Bell, 528.0, 0.07, 1.0, 0.35));
    let begin = out.len();
    say(d, out, 145.0, 0.09);
    for x in &mut out[begin..] {
        *x = x.clone().after(1.0).side(0.1);
    }
}

pub fn glasses(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(2300.0, 3300.0), side(d));
    out.push(v(Glass, f, 0.05, 0.35, 0.0).side(place));
    out.push(v(Glass, f * 1.19, 0.045, 0.40, 0.02).side(place));
    if d.next() < 0.3 {
        out.push(v(Glass, f * 0.94, 0.035, 0.35, 0.22).side(place));
    }
}
/// A mug on a table, now and then a chair.
pub fn table(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    out.push(v(Wood, d.between(150.0, 230.0), 0.16, 0.12, 0.0).side(place));
    out.push(v(Hiss, 600.0, 0.05, 0.05, 0.0).side(place));
    if d.next() < 0.3 {
        out.push(v(Reed, 92.0, 0.035, 0.30, 0.3).slide(0.9).swell(0.08).side(place));
    }
}
pub fn pour(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    out.push(v(Hiss, 1300.0, 0.06, 1.6, 0.0).swell(0.1).slide(0.5).side(place));
    for i in 0..9 {
        out.push(v(Sine, 420.0 + 45.0 * i as f32, 0.018, 0.09, 0.1 + 0.15 * i as f32 + d.between(0.0, 0.06)).slide(2.5).side(place));
    }
}

/// Three dances for squeezebox, in steps of a major scale above G.
const DANCES: [[i8; 48]; 3] = [
    [
        0, 2, 4, 7, 4, 2, 3, 5, 7, 5, 3, 1, 0, 2, 4, 7, 4, 2, 1, 3, 1, -1, -3, -1, 0, 2, 4, 7, 4, 2, 3, 5, 7, 9, 7, 5, 4, 7, 4, 1, 3, -1, 0, 2, 0, 0, 99, 99,
    ],
    [
        4, 99, 4, 4, 3, 2, 3, 99, 3, 3, 2, 1, 2, 3, 4, 5, 4, 2, 1, 99, 1, 1, 99, 99, 4, 99, 4, 4, 5, 6, 7, 99, 7, 7, 5, 3, 4, 3, 2, 1, -1, 1, 0, 99, 0, 0, 99, 99,
    ],
    [
        7, 6, 7, 4, 99, 2, 5, 4, 5, 3, 99, 1, 4, 3, 4, 2, 99, 0, 1, 2, 3, 4, 99, 4, 7, 6, 7, 9, 99, 7, 5, 4, 5, 7, 99, 5, 4, 2, 0, 1, -1, -3, 0, 99, 0, 0, 99, 99,
    ],
];
const CHORDS: [[i8; 8]; 3] = [[0, 3, 0, 4, 0, 3, 4, 0], [0, 4, 0, 4, 0, 3, 4, 0], [0, 3, 0, 4, 0, 3, 4, 0]];
fn major(step: i32) -> f32 {
    // Half tones above the key as factors.
    const F: [f32; 7] = [1.0, 1.122_46, 1.259_92, 1.334_84, 1.498_31, 1.681_79, 1.887_75];
    let up = step.div_euclid(7);
    F[step.rem_euclid(7) as usize] * if up >= 0 { (1 << up) as f32 } else { 1.0 / (1 << -up) as f32 }
}
/// The musician in the corner, one eighth at a time.
pub fn dance(d: &mut Dice, n: u32, out: Out) {
    let (round, at) = (n / 48, (n % 48) as usize);
    // Every dance twice, then a sip from the glass.
    if round % 5 == 4 {
        return;
    }
    let k = (round / 5 * 2 + round % 5 / 2) as usize % DANCES.len();
    let key = 196.0;
    let step = i32::from(DANCES[k][at]);
    if step != 99 {
        out.push(v(Reed, key * 2.0 * major(step), 0.050 * d.between(0.85, 1.1), 0.19, 0.0).swell(0.015).side(0.35));
    }
    let chord = i32::from(CHORDS[k][at / 6]);
    match at % 6 {
        0 => out.push(v(Pluck, key / 2.0 * major(chord), 0.13, 0.5, 0.0).side(0.1)),
        2 | 5 => {
            for n in [2, 4] {
                out.push(v(Reed, key * major(chord + n), 0.018, 0.11, 0.0).side(0.45));
            }
        }
        // Boots on the floor.
        3 => out.push(v(Drum, 80.0, 0.07, 0.12, 0.0).side(-0.2)),
        _ => {}
    }
}
/// A piano below moving pictures: quick runs over broken chords.
pub fn piano(d: &mut Dice, n: u32, out: Out) {
    const WAY: [i32; 8] = [0, 5, 3, 4, 0, 1, 4, 0];
    let chord = WAY[(n / 8 % 8) as usize];
    let key = 130.81;
    if n % 2 == 0 {
        let low = n % 4 == 0;
        let f = if low { key / 2.0 * major(chord) } else { key * major(chord + 2) };
        out.push(v(Pluck, f, if low { 0.10 } else { 0.06 }, 0.35, 0.0).side(-0.3));
    }
    if d.next() < 0.72 {
        let step = chord + 7 + [0, 2, 4, 5, 7, 9][d.of(6)];
        out.push(v(Pluck, key * 2.0 * major(step), 0.07, 0.5, 0.0).side(0.2));
        out.push(v(Bell, key * 2.0 * major(step), 0.03, 0.4, 0.0).side(0.2));
    }
}
/// The machine that shows the pictures.
pub fn reel(d: &mut Dice, _: u32, out: Out) {
    out.push(v(Hiss, 2100.0, 0.035 * d.between(0.8, 1.2), 0.03, 0.0).side(-0.6));
}
pub fn gasp(d: &mut Dice, n: u32, out: Out) {
    if d.next() < 0.5 {
        return laugh(d, n, out);
    }
    for _ in 0..5 {
        let (f, at, place) = (d.between(140.0, 260.0), d.between(0.0, 0.12), side(d));
        out.push(v(Talk, f, 0.05, 0.7, at).swell(0.15).slide(0.25).mouth(MOUTHS[3]).side(place));
    }
}

/// Struck metal with a body: hammer, anvil, bar.
pub fn strike(d: &mut Dice, out: Out, pitch: f32, loud: f32, at: f32) {
    let f = pitch * d.between(0.97, 1.03);
    out.push(v(Bell, f, loud, 0.5, at).side(0.1));
    out.push(v(Bell, f * 2.41, loud * 0.5, 0.35, at).side(0.1));
    out.push(v(Hiss, 2600.0, loud * 0.5, 0.03, at).side(0.1));
}
pub fn anvil(d: &mut Dice, n: u32, out: Out) {
    // Three blows and a small one that only bounces.
    match n % 8 {
        0 | 2 | 4 => {
            strike(d, out, 980.0, 0.15, 0.0);
            out.push(v(Drum, 90.0, 0.20, 0.15, 0.0));
        }
        5 => strike(d, out, 1240.0, 0.05, 0.0),
        _ => {}
    }
}
/// The hammer moved by steam.
pub fn hammer(d: &mut Dice, _: u32, out: Out) {
    out.push(v(Drum, 48.0, 0.45, 0.45, 0.0));
    out.push(v(Hiss, 300.0, 0.18, 0.12, 0.0));
    strike(d, out, 420.0, 0.06, 0.01);
    out.push(v(Hiss, 2300.0, 0.10, 0.6, 0.25).swell(0.05));
}
pub fn rivets(d: &mut Dice, _: u32, out: Out) {
    let (place, f) = (side(d), d.between(700.0, 1100.0));
    for i in 0..6 + d.of(7) {
        let at = i as f32 * 0.062;
        out.push(v(Bell, f, 0.06, 0.09, at).side(place));
        out.push(v(Hiss, 900.0, 0.07, 0.03, at).side(place));
    }
}
pub fn knock(d: &mut Dice, _: u32, out: Out) {
    let (place, f) = (side(d), d.between(380.0, 620.0));
    for i in 0..2 + d.of(4) {
        out.push(v(Wood, f, 0.11, 0.08, i as f32 * 0.21).side(place));
        out.push(v(Hiss, 1100.0, 0.05, 0.03, i as f32 * 0.21).side(place));
    }
}
pub fn saw(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    for i in 0..5 {
        let up = i % 2 == 0;
        out.push(v(Hiss, if up { 1500.0 } else { 1100.0 }, 0.09, 0.26, i as f32 * 0.27).swell(0.08).slide(if up { 0.8 } else { -0.8 }).side(place));
    }
}
/// A lathe that bites.
pub fn lathe(d: &mut Dice, _: u32, out: Out) {
    let (f, long) = (d.between(420.0, 640.0), d.between(0.8, 1.9));
    let place = side(d);
    out.push(v(Reed, f, 0.028, long, 0.0).swell(0.15).slide(0.12).side(place));
    out.push(v(Hiss, 3000.0, 0.05, long, 0.0).swell(0.1).side(place));
}
pub fn ratchet(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    for i in 0..5 + d.of(6) {
        out.push(v(Hiss, 2800.0, 0.06, 0.02, i as f32 * 0.055).side(place));
        out.push(v(Wood, 1500.0, 0.03, 0.03, i as f32 * 0.055).side(place));
    }
}
pub fn clatter(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    let mut at = 0.0;
    for _ in 0..4 + d.of(6) {
        let f = d.between(320.0, 1700.0);
        out.push(v(Bell, f, d.between(0.03, 0.09), d.between(0.08, 0.35), at).side(place));
        out.push(v(Hiss, f * 1.6, 0.05, 0.05, at).side(place));
        at += d.between(0.02, 0.14);
    }
}
pub fn chain(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    for i in 0..14 {
        let f = d.between(1500.0, 2300.0);
        out.push(v(Bell, f, 0.022, 0.07, i as f32 * 0.075).side(place));
    }
}
pub fn crate_down(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    out.push(v(Drum, 85.0, 0.22, 0.2, 0.0).side(place));
    out.push(v(Wood, 210.0, 0.14, 0.12, 0.0).side(place));
    out.push(v(Hiss, 500.0, 0.10, 0.10, 0.0).side(place));
}
pub fn creak(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    let f = d.between(140.0, 230.0);
    out.push(v(Reed, f, 0.028, 0.45, 0.0).swell(0.2).slide(0.7).side(place));
    out.push(v(Reed, f * 1.35, 0.022, 0.35, 0.5).swell(0.15).slide(-0.5).side(place));
}
pub fn squeak(d: &mut Dice, _: u32, out: Out) {
    let f = d.between(900.0, 1300.0);
    out.push(v(Flute, f, 0.016, 0.22, 0.0).swell(0.08).slide(0.6).side(0.4));
}

pub fn puff(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(900.0, 2200.0), side(d));
    out.push(v(Hiss, f, 0.13, d.between(0.5, 1.3), 0.0).swell(0.05).side(place));
}
pub fn valve(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    out.push(v(Hiss, 3600.0, 0.09, 1.8, 0.0).swell(0.25).side(place));
    out.push(v(Flute, 1180.0, 0.018, 1.5, 0.1).swell(0.4).slide(0.06).side(place));
}
pub fn shovel(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    out.push(v(Hiss, 1300.0, 0.13, 0.35, 0.0).swell(0.12).side(place));
    out.push(v(Bell, 520.0, 0.04, 0.15, 0.3).side(place));
    out.push(v(Hiss, 380.0, 0.16, 0.4, 0.55).swell(0.05).side(place));
}
pub fn crackle(d: &mut Dice, _: u32, out: Out) {
    let (f, loud, place) = (d.between(900.0, 3500.0), d.between(0.03, 0.12), side(d));
    out.push(v(Hiss, f, loud, d.between(0.01, 0.04), 0.0).side(place));
}
pub fn drip(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(700.0, 1700.0), side(d));
    out.push(v(Sine, f, d.between(0.03, 0.09), 0.09, 0.0).slide(4.0).side(place));
}
pub fn bubble(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(180.0, 620.0), side(d));
    out.push(v(Sine, f, d.between(0.04, 0.10), d.between(0.05, 0.12), 0.0).swell(0.01).slide(6.0).side(place));
}
pub fn splash(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    out.push(v(Hiss, d.between(700.0, 1300.0), 0.15, 0.6, 0.0).swell(0.03).side(place));
    for _ in 0..5 {
        let at = d.between(0.1, 0.6);
        out.push(v(Sine, d.between(600.0, 1500.0), 0.03, 0.08, at).slide(4.0).side(place));
    }
}

/// Somebody hums in the hot water.
pub fn hum(d: &mut Dice, _: u32, out: Out) {
    let mut step = d.of(4) as i32;
    let mut at = 0.0;
    for _ in 0..6 + d.of(5) {
        let long = [0.3, 0.3, 0.6][d.of(3)];
        out.push(v(Talk, 147.0 * major(step), 0.075, long, at).swell(0.06).mouth([300.0, 700.0]).side(-0.3));
        at += long;
        step = (step + [-2, -1, 1, 1, 2][d.of(5)]).clamp(-1, 6);
    }
}
pub fn chop(d: &mut Dice, _: u32, out: Out) {
    for i in 0..6 + d.of(8) {
        out.push(v(Wood, d.between(480.0, 560.0), 0.085, 0.05, i as f32 * 0.115).side(-0.4));
        out.push(v(Hiss, 2000.0, 0.035, 0.02, i as f32 * 0.115).side(-0.4));
    }
}
pub fn pots(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(500.0, 950.0), side(d));
    out.push(v(Bell, f, 0.08, 0.7, 0.0).side(place));
    out.push(v(Bell, f * 1.52, 0.05, 0.4, 0.05).side(place));
}
pub fn dough(d: &mut Dice, n: u32, out: Out) {
    out.push(v(Drum, 72.0, if n % 3 == 0 { 0.26 } else { 0.15 }, 0.16, 0.0).side(-0.3));
    out.push(v(Hiss, 350.0, 0.08, 0.10 * d.between(0.8, 1.2), 0.0).side(-0.3));
}
pub fn loom(d: &mut Dice, n: u32, out: Out) {
    // The shuttle flies over and the reed beats.
    let place = if n % 2 == 0 { -0.6 } else { 0.6 };
    out.push(v(Hiss, 1700.0, 0.06, 0.12, 0.0).swell(0.03).side(place));
    out.push(v(Wood, 420.0 * d.between(0.98, 1.02), 0.13, 0.07, 0.14).side(-place));
    out.push(v(Drum, 95.0, 0.15, 0.12, 0.27));
    out.push(v(Wood, 260.0, 0.13, 0.09, 0.27));
}
pub fn stamp(_: &mut Dice, _: u32, out: Out) {
    out.push(v(Hiss, 1500.0, 0.10, 0.5, 0.0).swell(0.3).slide(0.6));
    out.push(v(Drum, 52.0, 0.42, 0.40, 0.55));
    out.push(v(Hiss, 350.0, 0.18, 0.15, 0.55));
    out.push(v(Hiss, 2700.0, 0.08, 0.5, 0.75).swell(0.05));
}

/// A tractor or a roller: one large cylinder.
pub fn chug(d: &mut Dice, n: u32, out: Out) {
    let loud = if n % 4 == 0 { 0.34 } else { 0.24 };
    out.push(v(Drum, 62.0 * d.between(0.97, 1.03), loud, 0.13, 0.0));
    out.push(v(Hiss, 420.0, loud * 0.45, 0.07, 0.0).side(0.2));
}
pub fn blade(_: &mut Dice, _: u32, out: Out) {
    out.push(v(Hiss, 420.0, 0.20, 0.75, 0.0).swell(0.35).side(-0.4));
    out.push(v(Hiss, 700.0, 0.06, 0.6, 0.12).swell(0.25).side(0.4));
}
pub fn paddle(d: &mut Dice, _: u32, out: Out) {
    out.push(v(Hiss, d.between(500.0, 900.0), 0.15, 0.40, 0.0).swell(0.08).side(0.2));
    out.push(v(Drum, 100.0, 0.07, 0.14, 0.0).side(0.2));
}

pub fn zap(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    for i in 0..4 + d.of(9) {
        let at = i as f32 * 0.010 * d.between(0.7, 2.5);
        out.push(v(Hiss, d.between(2500.0, 4000.0), 0.12, 0.014, at).side(place));
    }
    out.push(v(Reed, 100.0, 0.05, 0.16, 0.0).side(place));
}
pub fn relays(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    let pace = d.between(0.035, 0.07);
    for i in 0..3 + d.of(10) {
        if d.next() < 0.75 {
            out.push(v(Wood, d.between(1700.0, 2300.0), 0.06, 0.018, i as f32 * pace).side(place));
            out.push(v(Hiss, 3300.0, 0.05, 0.010, i as f32 * pace).side(place));
        }
    }
}
/// LOTSE counts to three.
pub fn count(_: &mut Dice, _: u32, out: Out) {
    for (i, f) in [880.0, 880.0, 1318.5].into_iter().enumerate() {
        out.push(v(Sine, f, 0.022, 0.12, i as f32 * 0.2).side(0.4));
    }
}
pub fn beeps(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    for i in 0..2 + d.of(4) {
        let f = [660.0, 880.0, 990.0, 1320.0][d.of(4)];
        out.push(v(Sine, f, 0.028, 0.10, i as f32 * 0.12).side(place));
    }
}
pub fn servo(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(220.0, 480.0), side(d));
    let long = d.between(0.25, 0.7);
    out.push(v(Reed, f, 0.045, long, 0.0).swell(0.04).slide(d.between(-0.8, 1.2)).side(place));
    out.push(v(Hiss, 2400.0, 0.03, 0.03, long).side(place));
}
/// Punched cards rush by, a hopper full and then the next one.
pub fn cards(d: &mut Dice, n: u32, out: Out) {
    if n % 40 < 31 {
        out.push(v(Hiss, 1900.0 * d.between(0.9, 1.1), 0.12, 0.045, 0.0).side(-0.2));
        out.push(v(Wood, 900.0, 0.06, 0.025, 0.035).side(0.2));
    } else if n % 40 == 34 {
        crate_down(d, n, out);
    }
}
/// Someone looks for a station: whistling, a piece of music, signs.
pub fn dial(d: &mut Dice, n: u32, out: Out) {
    match n % 4 {
        0 => {
            out.push(v(Sine, 1700.0, 0.040, 0.9, 0.0).swell(0.2).slide(-0.8));
            out.push(v(Sine, 500.0, 0.034, 0.9, 0.8).swell(0.2).slide(1.6));
        }
        1 => {
            for i in 0..14 {
                let step = [0, 2, 4, 7, 5, 4, 2, 4][(i + d.of(2)) % 8];
                out.push(v(Pluck, 392.0 * major(step), 0.075, 0.30, i as f32 * 0.17));
            }
        }
        2 => {
            let mut at = 0.0;
            for _ in 0..14 {
                let long = if d.next() < 0.4 { 0.21 } else { 0.07 };
                out.push(v(Flute, 720.0, 0.040, long, at).swell(0.004));
                at += long + if d.next() < 0.25 { 0.2 } else { 0.07 };
            }
        }
        _ => say(d, out, 130.0, 0.10),
    }
}

/// Two or three calls of a small bird.
pub fn bird(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(1900.0, 3400.0), side(d));
    let (n, step, bend) = (2 + d.of(6), d.between(0.09, 0.2), d.between(-2.0, 3.0));
    for i in 0..n {
        let f = f * if i % 2 == 0 { 1.0 } else { 1.14 };
        out.push(v(Sine, f, 0.030, step * 0.8, i as f32 * step).swell(0.02).slide(bend).side(place));
    }
}
pub fn cricket(d: &mut Dice, _: u32, out: Out) {
    let place = side(d);
    for i in 0..5 {
        out.push(v(Sine, 4300.0, 0.012, 0.03, i as f32 * 0.045).swell(0.008).side(place));
    }
}
pub fn dove(d: &mut Dice, _: u32, out: Out) {
    let (f, place) = (d.between(380.0, 450.0), side(d));
    for (at, long, up) in [(0.0, 0.25, 1.0), (0.32, 0.55, 1.14), (1.0, 0.35, 1.0)] {
        out.push(v(Flute, f * up, 0.035, long, at).swell(0.08).side(place));
    }
}
pub fn steps(d: &mut Dice, _: u32, out: Out) {
    let (pace, way) = (d.between(0.42, 0.55), if d.next() < 0.5 { 1.0 } else { -1.0 });
    for i in 0..7 {
        // From one side to the other.
        let place = way * (i as f32 / 3.5 - 0.9);
        out.push(v(Wood, 330.0, 0.05, 0.05, i as f32 * pace).side(place.clamp(-1.0, 1.0)));
        out.push(v(Hiss, 900.0, 0.04, 0.05, i as f32 * pace).side(place.clamp(-1.0, 1.0)));
    }
}
pub fn tick(_: &mut Dice, n: u32, out: Out) {
    let f = if n % 2 == 0 { 1500.0 } else { 1180.0 };
    out.push(v(Wood, f, 0.09, 0.035, 0.0));
    out.push(v(Hiss, 2900.0, 0.04, 0.012, 0.0));
}
pub fn soft_tick(d: &mut Dice, n: u32, out: Out) {
    let begin = out.len();
    tick(d, n, out);
    out[begin..].iter_mut().for_each(|v| *v = v.clone().quiet(0.3).side(0.5));
}
pub fn chime(_: &mut Dice, _: u32, out: Out) {
    for (i, f) in [659.3, 523.3, 587.3, 392.0].into_iter().enumerate() {
        out.push(v(Bell, f, 0.10, 2.2, i as f32 * 0.5));
    }
}
pub fn horn(d: &mut Dice, _: u32, out: Out) {
    let f = [87.3, 98.0, 110.0][d.of(3)];
    out.push(v(Brass, f, 0.09, 1.8, 0.0).swell(0.25).side(0.5));
    out.push(v(Brass, f * 1.5, 0.06, 1.8, 0.0).swell(0.3).side(0.5));
}
pub fn whistle(_: &mut Dice, _: u32, out: Out) {
    for f in [587.0, 740.0, 880.0] {
        out.push(v(Reed, f, 0.030, 0.9, 0.0).swell(0.08).side(-0.4));
    }
    out.push(v(Hiss, 2400.0, 0.05, 0.9, 0.0).swell(0.1).side(-0.4));
}
/// Long, clear tones that come from very far.
pub fn far(d: &mut Dice, _: u32, out: Out) {
    let (step, place) = ([0, 2, 4, 6, 7, 9, 11][d.of(7)], side(d));
    out.push(v(Glass, 440.0 * major(step), 0.055, 4.0, 0.0).swell(0.4).side(place));
}
pub fn rotor(d: &mut Dice, _: u32, out: Out) {
    // It comes, passes and goes.
    let (f, place) = (d.between(170.0, 260.0), side(d));
    out.push(v(Reed, f, 0.050, 1.6, 0.0).swell(0.8).slide(0.10).side(place));
    out.push(v(Reed, f * 1.02, 0.050, 1.6, 1.3).swell(0.3).slide(-0.18).side(-place));
}
pub fn contract(d: &mut Dice, _: u32, out: Out) {
    // Metal that cools.
    let (f, place) = (d.between(1300.0, 2700.0), side(d));
    out.push(v(Bell, f, 0.05, 0.12, 0.0).side(place));
}
