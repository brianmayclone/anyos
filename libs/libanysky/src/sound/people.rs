//! What people do with their voices: talk in turns, murmur, laugh, call and hum.

use alloc::vec::Vec;

use super::deeds::major;
use super::throat::{Person, Sound, Throat};
use super::voice::{Dice, Voice, Wave::*};

type Out<'a> = &'a mut Vec<Voice>;

const fn person(pitch: f32, size: f32, edge: f32, side: f32, near: f32) -> Person {
    Person { pitch, size, edge, side, near }
}
/// The same people sit at the same places, so the ear gets to know them.
const GUESTS: [Person; 8] = [
    person(104.0, 1.00, 0.55, -0.45, 1.0),
    person(196.0, 0.86, 0.45, 0.40, 0.9),
    person(128.0, 0.97, 0.80, 0.70, 0.7),
    person(222.0, 0.84, 0.25, -0.70, 0.75),
    person(90.0, 1.04, 0.35, 0.15, 0.6),
    person(178.0, 0.89, 0.70, -0.15, 0.8),
    person(116.0, 0.98, 0.20, -0.60, 0.5),
    person(208.0, 0.85, 0.60, 0.60, 0.55),
];

/// Vowels, the frequent ones more than once.
const VOWELS: [[f32; 3]; 15] = [
    [500.0, 1450.0, 2450.0], [500.0, 1450.0, 2450.0], [500.0, 1400.0, 2450.0], [750.0, 1250.0, 2500.0], [750.0, 1250.0, 2500.0],
    [620.0, 1300.0, 2450.0], [620.0, 1300.0, 2450.0], [560.0, 1750.0, 2500.0], [400.0, 2050.0, 2600.0], [390.0, 1900.0, 2600.0],
    [290.0, 2200.0, 2950.0], [560.0, 980.0, 2400.0], [420.0, 820.0, 2400.0], [330.0, 850.0, 2250.0], [310.0, 1650.0, 2150.0],
];
const A: [f32; 3] = [730.0, 1250.0, 2500.0];
const UH: [f32; 3] = [520.0, 1400.0, 2450.0];
const M: [f32; 3] = [260.0, 1050.0, 2250.0];

fn sound(long: f32, mouth: [f32; 3], voice: f32, breath: f32, pitch: f32) -> Sound {
    Sound { long, mouth, voice, breath, teeth: 0.0, bright: 2500.0, pitch }
}
fn teeth(long: f32, mouth: [f32; 3], much: f32, bright: f32, pitch: f32) -> Sound {
    Sound { teeth: much, bright, ..sound(long, mouth, 0.0, 0.05, pitch) }
}
/// Lets somebody say it after `wait` seconds.
fn speak(out: Out, who: Person, loud: f32, wait: f32, sounds: Vec<Sound>) {
    out.push(Voice::speech(Throat::new(who, sounds), loud, wait));
}
/// Somebody like this, but not the same one.
fn like(d: &mut Dice, p: Person, near: f32) -> Person {
    Person { pitch: p.pitch * d.between(0.92, 1.1), size: p.size * d.between(0.97, 1.03), side: d.between(-0.85, 0.85), near, ..p }
}

/// What stands before or after a vowel.
fn consonant(d: &mut Dice, to: &mut Vec<Sound>, next: [f32; 3], pitch: f32) {
    let short = d.between(0.85, 1.2);
    match d.of(14) {
        0 | 1 => to.push(sound(0.065 * short, [270.0, 1500.0, 2400.0], 0.42, 0.0, pitch)),
        2 => to.push(sound(0.070 * short, M, 0.40, 0.0, pitch)),
        3 => to.push(sound(0.060 * short, [350.0, 1250.0, 2700.0], 0.55, 0.0, pitch)),
        4 => to.push(sound(0.060 * short, [480.0, 1100.0, 2300.0], 0.40, 0.25, pitch)),
        5 => to.push(sound(0.055 * short, [300.0, 900.0, 2200.0], 0.38, 0.05, pitch)),
        6 => to.push(teeth(0.085 * short, next, 0.55, 5600.0, pitch)),
        7 => to.push(teeth(0.090 * short, next, 0.60, 3000.0, pitch)),
        8 => to.push(teeth(0.075 * short, next, 0.28, 3900.0, pitch)),
        9 => to.push(teeth(0.070 * short, next, 0.16, 6500.0, pitch)),
        // The mouth is shut, then it bursts open: d, b, g with some voice ...
        10 | 11 => {
            to.push(sound(0.045 * short, [250.0, next[1] * 0.5 + 800.0, 2400.0], 0.14, 0.0, pitch));
            to.push(teeth(0.012, next, 0.35, [1100.0, 3600.0, 2000.0][d.of(3)], pitch));
        }
        // ... and t, p, k with a breath behind.
        12 => {
            to.push(sound(0.055 * short, next, 0.0, 0.0, pitch));
            to.push(teeth(0.014, next, 0.65, [1100.0, 4200.0, 2000.0][d.of(3)], pitch));
            to.push(sound(0.030, next, 0.05, 0.5, pitch));
        }
        _ => to.push(sound(0.055 * short, next, 0.10, 0.6, pitch)),
    }
}

/// A sentence of so many syllables.
fn sentence(d: &mut Dice, n: usize) -> Vec<Sound> {
    let mut to = Vec::new();
    // Sentences fall, questions rise, and everybody has a pace.
    let (asks, pace, lively) = (d.next() < 0.22, d.between(0.85, 1.2), d.between(0.5, 1.3));
    let mut beat = d.of(2);
    for i in 0..n {
        let way = i as f32 / n as f32;
        let last = i + 1 == n;
        beat += 1;
        let stress = beat >= 2 && d.next() < 0.6;
        let mut pitch = 1.10 - 0.20 * way + d.between(-0.03, 0.03) * lively;
        if stress {
            beat = 0;
            pitch += d.between(0.08, 0.28) * lively;
        }
        if last {
            pitch = if asks { 1.45 } else { 0.78 };
        }
        let vowel = VOWELS[if stress { 3 + d.of(12) } else { d.of(15) }];
        if d.next() < 0.88 {
            consonant(d, &mut to, vowel, pitch);
        }
        let long = pace * if last { d.between(0.14, 0.24) } else if stress { d.between(0.10, 0.16) } else { d.between(0.05, 0.085) };
        let loud = if stress { 1.0 } else { d.between(0.55, 0.8) } * (1.0 - 0.3 * way);
        to.push(sound(long, vowel, loud, 0.02, pitch));
        if d.next() < 0.33 {
            consonant(d, &mut to, vowel, pitch);
        }
        // A comma, or the search for a word.
        if !last && i > 2 && d.next() < 0.10 {
            if d.next() < 0.3 {
                to.push(sound(d.between(0.18, 0.32), UH, 0.5, 0.03, 0.92));
            }
            to.push(sound(d.between(0.10, 0.28), UH, 0.0, 0.03, 1.05));
        }
    }
    to
}
/// "Mhm", "ah" or "no": what those say who listen.
fn nod(d: &mut Dice) -> Vec<Sound> {
    match d.of(3) {
        0 => [(0.14, 0.95, 0.5), (0.05, 0.9, 0.05), (0.20, 1.2, 0.55)].map(|(long, pitch, loud)| sound(long, M, loud, 0.02, pitch)).to_vec(),
        1 => [(0.10, 1.35, 0.8), (0.22, 0.95, 0.6)].map(|(long, pitch, loud)| sound(long, A, loud, 0.06, pitch)).to_vec(),
        _ => sentence(d, 1),
    }
}

/// Somebody says something from anywhere in the room.
pub fn say(d: &mut Dice, out: Out, pitch: f32, loud: f32) {
    let who = Person { pitch, size: if pitch > 160.0 { 0.86 } else { 1.0 }, edge: d.between(0.2, 0.8), side: d.between(-0.8, 0.8), near: 0.8 };
    let n = 5 + d.of(8);
    speak(out, who, loud, 0.0, sentence(d, n));
}
/// Two people talk in turns, after a while two others.
pub fn chat(d: &mut Dice, n: u32, out: Out) {
    let n = n as usize;
    let who = GUESTS[(n / 6 * 2 + n % 2) % 8];
    let words = if d.next() < 0.2 { nod(d) } else { let n = 4 + d.of(8); sentence(d, n) };
    speak(out, who, d.between(0.09, 0.13), 0.0, words);
}
/// A full table: everybody has a say, and some do not wait.
pub fn banter(d: &mut Dice, n: u32, out: Out) {
    let n = n as usize;
    let who = GUESTS[(n * 5 + n / 8) % 8];
    let words = if d.next() < 0.25 { nod(d) } else { let n = 5 + d.of(9); sentence(d, n) };
    speak(out, who, d.between(0.06, 0.12) * (0.6 + 0.4 * who.near), 0.0, words);
}
/// The other tables: many voices, none of them clear.
pub fn babble(d: &mut Dice, _: u32, out: Out) {
    let p = GUESTS[d.of(8)];
    let near = d.between(0.0, 0.16);
    let who = like(d, p, near);
    let n = 8 + d.of(10);
    speak(out, who, d.between(0.05, 0.09), 0.0, sentence(d, n));
}
pub fn murmur(d: &mut Dice, _: u32, out: Out) {
    let p = GUESTS[d.of(8)];
    let who = Person { edge: 0.1, ..like(d, p, 0.25) };
    let n = 4 + d.of(7);
    speak(out, who, 0.065, 0.0, sentence(d, n));
}

/// Breath in gusts, and the cords swing in some of it.
fn laughter(d: &mut Dice, hearty: f32) -> Vec<Sound> {
    let mut to = Vec::new();
    // Everybody laughs with a vowel of their own, close to "uh" and "a".
    let t = d.next();
    let mouth = core::array::from_fn(|i| UH[i] + (A[i] - UH[i]) * t + d.between(-40.0, 40.0));
    let n = 3 + (hearty * 5.0) as usize + d.of(3);
    let (top, mut long) = (1.25 + 0.55 * hearty * d.between(0.7, 1.2), d.between(0.155, 0.195));
    to.push(sound(0.06, mouth, 0.0, 0.5 + 0.4 * hearty, top));
    for i in 0..n {
        let way = i as f32 / n as f32;
        // Up at first, then down as the air runs out.
        let rise = if i == 0 { 0.88 } else { 1.0 - 0.38 * way };
        let pitch = top * rise * d.between(0.95, 1.06);
        let loud = (1.0 - 0.65 * way) * d.between(0.75, 1.1);
        // Now and then only air comes.
        let voice = if d.next() < 0.12 + 0.3 * way { 0.12 } else { 1.0 };
        to.push(sound(long * 0.22, mouth, loud * voice, 0.25 * loud, pitch * 1.07));
        to.push(sound(long * 0.24, mouth, loud * voice * 0.8, 0.2 * loud, pitch * 0.92));
        to.push(sound(long * 0.54, mouth, 0.02, 0.55 * loud, pitch * 0.90));
        long *= d.between(1.0, 1.07);
    }
    if d.next() < 0.3 + 0.5 * hearty {
        // And in again.
        to.push(sound(0.09, UH, 0.0, 0.0, 1.0));
        to.push(sound(d.between(0.22, 0.38), [600.0, 1700.0, 2700.0], 0.0, 0.42, 1.2));
    }
    to
}
/// Laughing with the mouth shut.
fn chuckle(d: &mut Dice) -> Vec<Sound> {
    let mut to = Vec::new();
    for i in 0..3 + d.of(3) {
        let pitch = (1.25 - 0.08 * i as f32) * d.between(0.95, 1.05);
        to.push(sound(0.075, M, 0.9 - 0.13 * i as f32, 0.1, pitch));
        to.push(sound(d.between(0.07, 0.10), M, 0.0, 0.35, pitch * 0.9));
    }
    to
}
pub fn laugh(d: &mut Dice, _: u32, out: Out) {
    let who = GUESTS[d.of(6)];
    let hearty = d.next();
    let sounds = if d.next() < 0.3 { chuckle(d) } else { laughter(d, hearty) };
    speak(out, who, d.between(0.08, 0.12), 0.0, sounds);
}
/// One begins, and others cannot help it.
pub fn mirth(d: &mut Dice, _: u32, out: Out) {
    let first = d.of(8);
    speak(out, GUESTS[first], 0.12, 0.0, laughter(d, 0.9));
    let mut wait = 0.0;
    for i in 1..2 + d.of(4) {
        wait += d.between(0.15, 0.5);
        let who = GUESTS[(first + i * 3) % 8];
        let hearty = d.between(0.1, 0.9);
        let sounds = if d.next() < 0.25 { chuckle(d) } else { laughter(d, hearty) };
        speak(out, who, d.between(0.06, 0.10), wait, sounds);
    }
}
/// Children at the water.
pub fn giggle(d: &mut Dice, _: u32, out: Out) {
    let side = d.between(-0.6, 0.6);
    let mut wait = 0.0;
    for i in 0..1 + d.of(3) {
        let who = Person { pitch: d.between(270.0, 340.0), size: 0.72, edge: 0.35, side: side + 0.2 * i as f32, near: 0.6 };
        let hearty = d.between(0.3, 1.0);
        speak(out, who, d.between(0.07, 0.11), wait, laughter(d, hearty));
        wait += d.between(0.2, 0.7);
    }
}
/// The hall in front of a screen: one laughs, or all hold their breath.
pub fn gasp(d: &mut Dice, n: u32, out: Out) {
    if d.next() < 0.5 {
        return mirth(d, n, out);
    }
    for i in 0..5 {
        let who = like(d, GUESTS[i], 0.45);
        let (wait, high) = (d.between(0.0, 0.16), d.between(1.3, 1.6));
        let o = [560.0, 980.0, 2400.0];
        let sounds = [sound(0.16, UH, 0.0, 0.6, 1.1), sound(0.25, o, 0.6, 0.2, high), sound(d.between(0.2, 0.45), o, 0.35, 0.15, high * 0.75)];
        speak(out, who, 0.07, wait, sounds.to_vec());
    }
}

/// A call across the yard.
pub fn call(d: &mut Dice, _: u32, out: Out) {
    let who = Person { edge: 0.95, near: 0.55, ..like(d, GUESTS[2], 0.55) };
    let o = [480.0, 900.0, 2400.0];
    let sounds = [
        sound(0.05, o, 0.1, 0.5, 1.4), sound(0.17, o, 0.9, 0.05, 1.5), sound(0.06, [350.0, 1250.0, 2700.0], 0.6, 0.0, 1.7),
        sound(0.28, A, 1.0, 0.05, 2.0), sound(0.26, A, 0.7, 0.08, 1.45),
    ];
    speak(out, who, 0.12, 0.0, sounds.to_vec());
}
/// Someone at a loudspeaker, between two tones.
pub fn speaker(d: &mut Dice, _: u32, out: Out) {
    out.push(Voice::new(Bell, 660.0, 0.07, 0.8, 0.0));
    out.push(Voice::new(Bell, 528.0, 0.07, 1.0, 0.35));
    // Loudspeakers are thin and sharp.
    let who = Person { pitch: 145.0, size: 0.93, edge: 1.0, side: 0.1, near: 0.5 };
    let n = 9 + d.of(6);
    speak(out, who, 0.11, 1.0, sentence(d, n));
}
/// Somebody hums at work or in the hot water.
pub fn hum(d: &mut Dice, _: u32, out: Out) {
    let mut step = d.of(4) as i32;
    let mut to = Vec::new();
    for _ in 0..6 + d.of(5) {
        let long = [0.3, 0.3, 0.6][d.of(3)];
        to.push(sound(0.05, M, 0.55, 0.02, major(step)));
        to.push(sound(long - 0.05, M, 1.0, 0.02, major(step)));
        step = (step + [-2, -1, 1, 1, 2][d.of(5)]).clamp(-1, 6);
    }
    speak(out, Person { pitch: 147.0, size: 1.0, edge: 0.3, side: -0.3, near: 0.8 }, 0.10, 0.0, to);
}
