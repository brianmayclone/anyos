//! Makes pieces of music out of the style of an isle. Every piece has its own
//! key, pace, form, instruments, two rows of chords and two melodies that come
//! back to what they said before. Between two pieces it is quiet for a while.
//! From one isle to the next the music fades out and the other one fades in.

use alloc::vec::Vec;

use super::tunes::{Figure, Lead, Style, Tune, NO};
use super::voice::{Dice, Noise, Voice, Wave};
use crate::math::hash;

/// Bars in a part of a piece.
const PART: u32 = 8;
/// Seconds to fade out and in.
const OUT: f32 = 1.3;
const IN: f32 = 2.4;

// Who plays in a part.
const PAD: u8 = 1;
const BASS: u8 = 2;
const HAND: u8 = 4;
const LEAD: u8 = 8;
/// A second voice above the melody.
const TWO: u8 = 16;
const DRUMS: u8 = 32;
/// The other chords, the other melody and the other instrument.
const OTHER: u8 = 64;
const ALL: u8 = PAD | BASS | HAND | LEAD | DRUMS;

const FORMS: [&[u8]; 6] = [
    &[PAD | LEAD, PAD | BASS | HAND | LEAD, ALL | OTHER, ALL | TWO],
    &[HAND, BASS | HAND | LEAD, PAD | LEAD | OTHER, ALL, ALL | TWO],
    &[PAD | BASS, BASS | HAND | DRUMS | LEAD, PAD | HAND | OTHER, ALL | OTHER, PAD | LEAD],
    &[HAND | BASS | DRUMS, ALL, BASS | HAND | LEAD | OTHER, ALL | TWO, HAND | LEAD],
    &[PAD | HAND, PAD | HAND | LEAD | OTHER, ALL, PAD | BASS | DRUMS, ALL | TWO | OTHER],
    &[LEAD, HAND | LEAD, ALL | OTHER, PAD | HAND | BASS, ALL],
];

type Motif = [Option<i32>; 20];

/// What was decided for the piece that plays.
struct Piece {
    form: &'static [u8],
    key: f32,
    eighth: f32,
    chords: [[u8; 8]; 2],
    leads: [Lead; 2],
    motifs: [[Motif; 2]; 2],
    figures: [Figure; 2],
    walk: Figure,
    drums: &'static [u8],
    /// Half tones by which the last part is higher.
    lift: i32,
}

pub struct Music {
    dice: Dice,
    tune: Tune,
    /// How much of it is to be heard while the tune changes.
    much: f32,
    voices: Vec<Voice>,
    wait: f32,
    beat: u32,
    piece: Option<Piece>,
    /// The form and the first instrument of the last piece, not to be repeated.
    last: [usize; 2],
}

impl Default for Music {
    fn default() -> Self {
        Music { dice: Dice(77), tune: Tune::Home, much: 0.0, voices: Vec::new(), wait: 0.6, beat: 0, piece: None, last: [usize::MAX; 2] }
    }
}

fn shift(mut f: f32, half: i32) -> f32 {
    const HALF: f32 = 1.059_463_1;
    for _ in 0..half.abs() {
        f = if half > 0 { f * HALF } else { f / HALF };
    }
    f
}
fn pitch(style: &Style, key: f32, step: i32) -> f32 {
    shift(key, style.scale[step.rem_euclid(7) as usize] + 12 * step.div_euclid(7))
}

fn pick<T: Copy>(dice: &mut Dice, list: &[T]) -> T {
    list[dice.of(list.len())]
}
/// Any of `n` but the last one.
fn fresh(dice: &mut Dice, n: usize, last: &mut usize) -> usize {
    let mut k = dice.of(n);
    if k == *last && n > 1 {
        k = (k + 1 + dice.of(n - 1)) % n;
    }
    *last = k;
    k
}

/// Two bars of melody as steps above the chord.
fn think(dice: &mut Dice, style: &Style) -> Motif {
    let mut motif: Motif = [None; 20];
    let mut at = [0, 2, 4][dice.of(3)];
    for i in 0..style.bar * 2 {
        let first = i % style.bar == 0;
        let much = if i % 2 == 0 { style.dense + 26 } else { style.dense };
        let plays = first || dice.next() * 100.0 < much as f32;
        if !plays {
            continue;
        }
        at = (at + [-2, -1, -1, 1, 1, 2, 3][dice.of(7)]).clamp(-2, 8);
        // Heavy beats rest on tones of the chord.
        motif[i as usize] = Some(if first { at / 2 * 2 } else { at });
    }
    motif
}
/// The same melody with another end.
fn answer(dice: &mut Dice, style: &Style, motif: &Motif) -> Motif {
    let other = think(dice, style);
    let mut out = *motif;
    let from = (style.bar + style.bar / 2) as usize;
    out[from..].copy_from_slice(&other[from..]);
    out
}

impl Music {
    pub fn seed(&mut self, seed: u32) {
        self.dice.0 ^= hash(seed ^ 0x3A17);
    }

    fn compose(&mut self) -> Piece {
        let style = self.tune.style();
        let d = &mut self.dice;
        let form = FORMS[fresh(d, FORMS.len(), &mut self.last[0])];
        let first = fresh(d, style.leads.len(), &mut self.last[1]);
        let second = (first + 1 + d.of(style.leads.len() - 1)) % style.leads.len();
        let row = d.of(style.chords.len());
        let other = (row + 1 + d.of(style.chords.len() - 1)) % style.chords.len();
        let motifs = [(); 2].map(|()| {
            let m = think(d, style);
            [m, answer(d, style, &m)]
        });
        Piece {
            form,
            key: pick(d, &style.keys),
            eighth: style.eighth * d.between(0.92, 1.10),
            chords: [style.chords[row], style.chords[other]],
            leads: [style.leads[first], style.leads[second]],
            motifs,
            figures: [pick(d, style.figures), pick(d, style.figures)],
            walk: pick(d, style.walks),
            drums: if style.drums.is_empty() { b"" } else { pick(d, style.drums) },
            lift: [0, 0, 2, 3][d.of(4)],
        }
    }

    /// `tune` is where the player is now, `signal` whether the signals show.
    pub fn step(&mut self, dt: f32, tune: Tune, signal: bool) {
        self.voices.retain(|v| !v.over());
        if tune != self.tune {
            self.much -= dt / OUT;
            if self.much <= 0.0 {
                self.voices.clear();
                (self.tune, self.much, self.beat, self.piece, self.wait, self.last) = (tune, 0.0, 0, None, 0.3, [usize::MAX; 2]);
            }
        } else {
            self.much = (self.much + dt / IN).min(1.0);
        }
        self.wait -= dt;
        if self.wait > 0.0 {
            return;
        }
        let piece = match self.piece.take() {
            Some(p) => p,
            None => self.compose(),
        };
        self.wait += piece.eighth;
        self.play(&piece, signal);
        self.beat += 1;
        if self.beat > piece.form.len() as u32 * PART * self.tune.style().bar {
            self.beat = 0;
            self.wait += self.tune.style().rest * self.dice.between(1.0, 2.2);
        } else {
            self.piece = Some(piece);
        }
    }

    /// All that begins with this eighth.
    fn play(&mut self, piece: &Piece, signal: bool) {
        let style = self.tune.style();
        let d = &mut self.dice;
        let voices = &mut self.voices;
        let mut add = |v: Voice| {
            if voices.len() < 48 {
                voices.push(v);
            }
        };
        let (bar, at) = (self.beat / style.bar, self.beat % style.bar);
        let parts = piece.form.len() as u32;
        let part = (bar / PART).min(parts - 1);
        let long = piece.eighth * style.bar as f32;
        let key = if part + 1 == parts && part > 2 { shift(piece.key, piece.lift) } else { piece.key };
        if bar == parts * PART {
            // The last chord rings out.
            for (i, n) in [0, 4, 7, 9].into_iter().enumerate() {
                add(Voice::new(style.pad.0, pitch(style, key, n), style.pad.1, long.max(2.0), 0.0).swell(0.15).side(i as f32 * 0.4 - 0.6));
            }
            return add(Voice::new(style.bass.0, key / 2.0, style.bass.1, 2.5, 0.0));
        }
        let who = piece.form[part as usize];
        let other = usize::from(who & OTHER != 0);
        let chord = i32::from(piece.chords[other][(bar % PART) as usize]);
        // Nobody plays twice exactly alike.
        let hand = d.between(0.82, 1.08);
        let late = d.between(0.0, 0.012);

        if at == 0 && who & PAD != 0 {
            for (i, n) in [0, 2, 4].into_iter().enumerate() {
                add(Voice::new(style.pad.0, pitch(style, key, chord + n), style.pad.1, long * 1.12, 0.0).swell((long * 0.25).min(0.8)).side(i as f32 * 0.5 - 0.5));
            }
        }
        if who & BASS != 0 {
            let n = piece.walk[at as usize];
            if n != NO {
                add(Voice::new(style.bass.0, pitch(style, key / 2.0, chord + i32::from(n)), style.bass.1 * hand, style.bass.2, late));
            }
        }
        if who & HAND != 0 {
            let n = piece.figures[other][at as usize];
            let Lead(wave, loud, up, rings) = style.hand;
            if n != NO {
                add(Voice::new(wave, pitch(style, key, chord + i32::from(n) + 7 * up), loud * hand, rings, late).side(-0.4));
            }
        }
        if who & DRUMS != 0 {
            if let Some(c) = piece.drums.get(at as usize) {
                // The last bar of a row leads over to the next one.
                let c = if bar % PART == PART - 1 && *c == b' ' && d.next() < 0.35 { b'h' } else { *c };
                match c {
                    b'b' => add(Voice::new(Wave::Drum, 58.0, 0.17 * hand, 0.35, 0.0)),
                    b's' => {
                        add(Voice::new(Wave::Hiss, 1500.0, 0.040 * hand, 0.13, late).side(0.15));
                        add(Voice::new(Wave::Drum, 170.0, 0.045 * hand, 0.10, late).side(0.15));
                    }
                    b'h' => add(Voice::new(Wave::Hiss, 3600.0, 0.022 * hand, 0.05, late).side(0.5)),
                    b'w' => add(Voice::new(Wave::Wood, 820.0, 0.045 * hand, 0.09, late).side(-0.5)),
                    b'm' => add(Voice::new(Wave::Bell, 1240.0, 0.030 * hand, 0.35, late).side(0.6)),
                    _ => {}
                }
            }
        }
        if signal {
            // The signals run along as quick, thin tones.
            for i in 0..2 {
                let n = [0, 4, 7, 9, 4, 11, 2, 7][((at * 2 + i) % 8) as usize];
                add(Voice::new(Wave::Sine, pitch(style, key * 2.0, chord + n), 0.022, 0.20, i as f32 * piece.eighth / 2.0).side(0.6 - 1.2 * i as f32));
            }
        }
        if who & LEAD != 0 {
            // Say it, say it with another end, once more, and come to rest.
            let motif = &piece.motifs[other][usize::from(bar % 4 >= 2)];
            let from = ((bar % 2) * style.bar + at) as usize;
            let rests = bar % PART == PART - 1;
            let note = if rests { (at == 0).then_some(0) } else { motif[from] };
            if let Some(n) = note {
                let Lead(wave, loud, up, rings) = piece.leads[other];
                let end = (style.bar * 2) as usize;
                let next = if rests { style.bar as usize } else { (from + 1..end).find(|i| motif[*i].is_some()).unwrap_or(end) - from };
                let seconds = if rings > 0.0 { rings } else { (next as f32 * piece.eighth * 0.98).min(3.0) };
                let step = chord + n + 7 * up;
                let voice = |step: i32, loud: f32| {
                    let v = Voice::new(wave, pitch(style, key, step), loud, seconds, late);
                    if rings > 0.0 { v } else { v.swell(0.05) }
                };
                add(voice(step, loud * hand).side(0.25));
                if who & TWO != 0 {
                    add(voice(step + 2, loud * hand * 0.45).side(-0.3));
                }
            }
        }
    }

    pub fn sample(&mut self, noise: &mut Noise) -> [f32; 2] {
        let mut out = [0.0; 2];
        for v in &mut self.voices {
            let s = v.next(noise);
            out = [out[0] + s[0], out[1] + s[1]];
        }
        // An ear hears a square as an even way.
        let much = self.much * self.much * 1.6 * self.tune.style().loud;
        out.map(|v| v * much)
    }
}
