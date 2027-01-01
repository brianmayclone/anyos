//! What the music of each isle is made of: scale, pace, chords, instruments
//! and rhythms. `music` makes new pieces of it all the time.

use super::voice::Wave::{self, *};

/// Where a piece belongs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Tune {
    Title,
    #[default]
    Home,
    Spring, Glass, Storm, Growth, Archive, Launch, Orbit, Wreck,
}
pub const TUNES: [Tune; 10] = [
    Tune::Title, Tune::Home, Tune::Spring, Tune::Glass, Tune::Storm, Tune::Growth, Tune::Archive, Tune::Launch, Tune::Orbit, Tune::Wreck,
];

/// An instrument that sings: wave, loudness, octaves above the key, seconds
/// it rings on (0 for one that holds its tones).
#[derive(Clone, Copy)]
pub struct Lead(pub Wave, pub f32, pub i32, pub f32);

/// Tones of the chord that run through the bar, `NO` where it is silent.
pub type Figure = &'static [i8];
pub const NO: i8 = -99;

pub struct Style {
    /// Brings all isles to the same loudness.
    pub loud: f32,
    /// Steps of the scale in half tones.
    pub scale: [i32; 7],
    pub keys: [f32; 3],
    /// Seconds of an eighth, and how many are in a bar.
    pub eighth: f32,
    pub bar: u32,
    /// Chords for eight bars. A piece takes two of these rows.
    pub chords: &'static [[u8; 8]],
    pub leads: &'static [Lead],
    /// The floor of long chords.
    pub pad: (Wave, f32),
    /// What accompanies, as instrument and as rhythms.
    pub hand: Lead,
    pub figures: &'static [Figure],
    pub bass: (Wave, f32, f32),
    /// Steps above the root for every eighth.
    pub walks: &'static [Figure],
    /// Letters for every eighth: `b` large drum, `s` snare, `h` tin, `w` wood,
    /// `m` hammer on metal.
    pub drums: &'static [&'static [u8]],
    /// How many of a hundred light eighths the melody plays.
    pub dense: u32,
    /// Seconds of silence between two pieces, at least.
    pub rest: f32,
}

const DORIAN: [i32; 7] = [0, 2, 3, 5, 7, 9, 10];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
const PHRYGIAN: [i32; 7] = [0, 1, 3, 5, 7, 8, 10];
const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const LYDIAN: [i32; 7] = [0, 2, 4, 6, 7, 9, 11];
const MIXOLYDIAN: [i32; 7] = [0, 2, 4, 5, 7, 9, 10];

static STYLES: [Style; 10] = [
    // The title: a broad, slow waltz of strings.
    Style {
        loud: 1.05, scale: DORIAN, keys: [146.83, 130.81, 164.81], eighth: 0.42, bar: 6,
        chords: &[[0, 3, 0, 6, 2, 3, 4, 4], [0, 6, 5, 2, 3, 0, 6, 4], [2, 6, 3, 0, 2, 6, 4, 4]],
        leads: &[Lead(Bow, 0.060, 1, 0.0), Lead(Flute, 0.055, 1, 0.0), Lead(Bell, 0.12, 1, 2.4)],
        pad: (Bow, 0.026), hand: Lead(Pluck, 0.070, 0, 0.9),
        figures: &[&[0, NO, 2, NO, 4, NO], &[0, 2, 4, 7, 4, 2]],
        bass: (Pluck, 0.18, 2.0), walks: &[&[0, NO, NO, NO, NO, NO]],
        drums: &[], dense: 24, rest: 5.0,
    },
    // The workshop: the old waltz for music box and harmonium.
    Style {
        loud: 0.78, scale: DORIAN, keys: [146.83, 130.81, 164.81], eighth: 0.36, bar: 6,
        chords: &[[0, 3, 0, 4, 5, 3, 6, 4], [0, 6, 3, 0, 2, 5, 4, 4], [0, 5, 2, 6, 0, 3, 6, 6], [3, 0, 6, 2, 3, 0, 4, 4]],
        leads: &[Lead(Bell, 0.13, 1, 1.9), Lead(Reed, 0.045, 1, 0.0), Lead(Bow, 0.050, 1, 0.0), Lead(Pluck, 0.13, 1, 1.2)],
        pad: (Reed, 0.030), hand: Lead(Pluck, 0.060, 0, 0.5),
        figures: &[&[NO, NO, 2, NO, 4, NO], &[0, 2, 4, 2, 4, 2], &[NO, NO, 4, 2, 4, NO]],
        bass: (Pluck, 0.20, 1.5), walks: &[&[0, NO, NO, NO, NO, NO], &[0, NO, NO, NO, 4, NO]],
        drums: &[b"w   w ", b"b h h ", b""], dense: 36, rest: 8.0,
    },
    // The isle of the spring: bright, with a harp that runs like water.
    Style {
        loud: 0.95, scale: MAJOR, keys: [146.83, 174.61, 130.81], eighth: 0.235, bar: 6,
        chords: &[[0, 3, 0, 4, 5, 3, 1, 4], [0, 5, 3, 4, 0, 5, 1, 4], [3, 0, 3, 0, 5, 1, 4, 4], [0, 2, 3, 0, 3, 0, 4, 4]],
        leads: &[Lead(Flute, 0.070, 1, 0.0), Lead(Bow, 0.050, 1, 0.0), Lead(Bell, 0.10, 1, 1.5)],
        pad: (Bow, 0.018), hand: Lead(Pluck, 0.085, 0, 0.9),
        figures: &[&[0, 2, 4, 7, 4, 2], &[0, 4, 7, 9, 7, 4], &[7, 4, 2, 0, 2, 4]],
        bass: (Pluck, 0.12, 1.2), walks: &[&[0, NO, NO, 4, NO, NO], &[0, NO, NO, 0, NO, 4]],
        drums: &[b"", b"w  w w"], dense: 40, rest: 7.0,
    },
    // The bank of glass: five slow beats, thin and clear.
    Style {
        loud: 0.82, scale: LYDIAN, keys: [164.81, 185.0, 146.83], eighth: 0.31, bar: 10,
        chords: &[[0, 1, 0, 1, 5, 1, 4, 4], [0, 4, 5, 1, 0, 4, 1, 1], [5, 2, 1, 0, 5, 2, 4, 1]],
        leads: &[Lead(Glass, 0.080, 2, 2.6), Lead(Bell, 0.09, 1, 2.6), Lead(Flute, 0.040, 1, 0.0)],
        pad: (Glass, 0.034), hand: Lead(Glass, 0.036, 1, 1.4),
        figures: &[&[0, NO, 4, NO, 7, NO, 9, NO, 7, NO], &[0, 4, NO, 7, NO, 11, NO, 9, 7, NO]],
        bass: (Sine, 0.085, 2.6), walks: &[&[0, NO, NO, NO, NO, NO, 4, NO, NO, NO]],
        drums: &[], dense: 20, rest: 9.0,
    },
    // The edge of storms: driving, dark, with drums.
    Style {
        loud: 1.45, scale: PHRYGIAN, keys: [110.0, 123.47, 98.0], eighth: 0.205, bar: 8,
        chords: &[[0, 0, 1, 0, 5, 5, 6, 6], [0, 5, 3, 1, 0, 5, 6, 6], [3, 3, 0, 0, 5, 6, 1, 1], [0, 1, 0, 6, 0, 1, 5, 6]],
        leads: &[Lead(Bow, 0.085, 1, 0.0), Lead(Brass, 0.080, 1, 0.0), Lead(Reed, 0.060, 1, 0.0)],
        pad: (Bow, 0.026), hand: Lead(Bow, 0.042, 1, 0.19),
        figures: &[&[0, 0, 2, 0, 4, 0, 2, 0], &[0, NO, 0, 4, NO, 0, 2, NO], &[0, 2, 4, 2, 0, 2, 4, 7]],
        bass: (Pluck, 0.085, 0.45), walks: &[&[0, NO, 0, NO, 0, NO, 0, 4], &[0, NO, NO, 0, NO, NO, 0, NO]],
        drums: &[b"b  bs  b", b"b b s bs", b"b   s   "], dense: 38, rest: 6.0,
    },
    // The isle of growth: seven beats on wood.
    Style {
        loud: 0.82, scale: MIXOLYDIAN, keys: [130.81, 146.83, 116.54], eighth: 0.24, bar: 7,
        chords: &[[0, 6, 0, 6, 3, 0, 6, 4], [0, 3, 6, 0, 0, 3, 4, 4], [3, 0, 6, 0, 3, 5, 4, 6]],
        leads: &[Lead(Flute, 0.066, 1, 0.0), Lead(Wood, 0.17, 1, 0.8), Lead(Pluck, 0.12, 1, 1.0)],
        pad: (Flute, 0.018), hand: Lead(Wood, 0.085, 0, 0.5),
        figures: &[&[0, NO, 4, 7, NO, 4, 2], &[0, 4, 2, 7, 4, 9, 7], &[NO, 4, NO, 7, 4, NO, 4]],
        bass: (Wood, 0.14, 0.9), walks: &[&[0, NO, NO, 4, NO, 0, NO], &[0, NO, 0, NO, NO, 4, NO]],
        drums: &[b"w wh wh", b"b  h w ", b"  w  ww"], dense: 42, rest: 7.0,
    },
    // The old computing centre: machines that still count.
    Style {
        loud: 1.25, scale: MINOR, keys: [110.0, 103.83, 116.54], eighth: 0.19, bar: 8,
        chords: &[[0, 0, 5, 5, 3, 3, 4, 4], [0, 0, 2, 2, 5, 5, 6, 6], [5, 5, 0, 0, 3, 3, 6, 4]],
        leads: &[Lead(Sine, 0.060, 2, 0.7), Lead(Glass, 0.065, 2, 1.8), Lead(Reed, 0.035, 1, 0.0)],
        pad: (Reed, 0.020), hand: Lead(Sine, 0.046, 1, 0.16),
        figures: &[&[0, 7, 4, 7, 2, 7, 4, 9], &[0, 0, 7, NO, 4, 4, NO, 9], &[0, 2, 4, 7, 9, 7, 4, 2]],
        bass: (Sine, 0.075, 0.9), walks: &[&[0, NO, NO, 0, NO, NO, NO, NO], &[0, NO, NO, NO, 7, NO, 0, NO]],
        drums: &[b"h hhh hh", b"b  h  h ", b""], dense: 22, rest: 8.0,
    },
    // The launch field: a march that would like to be off.
    Style {
        loud: 1.15, scale: MAJOR, keys: [116.54, 130.81, 146.83], eighth: 0.255, bar: 8,
        chords: &[[0, 3, 0, 4, 0, 3, 4, 0], [0, 5, 3, 4, 0, 5, 1, 4], [3, 4, 2, 5, 3, 4, 0, 4], [5, 3, 0, 4, 5, 3, 4, 4]],
        leads: &[Lead(Brass, 0.066, 1, 0.0), Lead(Bow, 0.056, 1, 0.0), Lead(Flute, 0.060, 2, 0.0)],
        pad: (Brass, 0.018), hand: Lead(Pluck, 0.065, 0, 0.4),
        figures: &[&[NO, NO, 2, NO, NO, NO, 4, NO], &[0, NO, 4, 2, 0, NO, 4, 7], &[NO, 4, NO, 4, NO, 4, 7, 4]],
        bass: (Pluck, 0.13, 0.8), walks: &[&[0, NO, NO, NO, 4, NO, NO, NO], &[0, NO, NO, 0, 4, NO, 2, NO]],
        drums: &[b"b s b ss", b"b  sb s ", b"s sss ss"], dense: 30, rest: 6.0,
    },
    // Up there: hardly any time at all.
    Style {
        loud: 1.05, scale: LYDIAN, keys: [110.0, 123.47, 98.0], eighth: 0.62, bar: 8,
        chords: &[[0, 1, 0, 4, 5, 1, 0, 0], [0, 4, 1, 5, 0, 4, 1, 1], [5, 1, 0, 2, 5, 1, 4, 4]],
        leads: &[Lead(Glass, 0.080, 2, 4.0), Lead(Bow, 0.036, 2, 0.0), Lead(Sine, 0.060, 2, 3.0)],
        pad: (Bow, 0.030), hand: Lead(Glass, 0.034, 2, 3.0),
        figures: &[&[0, NO, NO, 4, NO, NO, 8, NO], &[NO, NO, 7, NO, 4, NO, NO, 9]],
        bass: (Sine, 0.10, 4.6), walks: &[&[0, NO, NO, NO, NO, NO, NO, NO]],
        drums: &[], dense: 10, rest: 6.0,
    },
    // The isle of the wreck: a song of sailors with a squeezebox.
    Style {
        loud: 1.20, scale: MINOR, keys: [146.83, 130.81, 164.81], eighth: 0.225, bar: 6,
        chords: &[[0, 0, 6, 6, 0, 0, 4, 0], [0, 2, 6, 0, 5, 2, 6, 4], [2, 6, 0, 4, 2, 6, 4, 0], [5, 6, 0, 0, 5, 6, 4, 4]],
        leads: &[Lead(Reed, 0.060, 1, 0.0), Lead(Bow, 0.056, 1, 0.0), Lead(Flute, 0.060, 2, 0.0)],
        pad: (Reed, 0.020), hand: Lead(Reed, 0.030, 0, 0.16),
        figures: &[&[NO, NO, 2, NO, NO, 2], &[NO, 2, 4, NO, 2, 4], &[0, NO, 4, 0, NO, 4]],
        bass: (Pluck, 0.13, 0.7), walks: &[&[0, NO, NO, 4, NO, NO], &[0, NO, 0, 4, NO, 2]],
        drums: &[b"b  s  ", b"b  s m", b"w  w w"], dense: 44, rest: 7.0,
    },
];

impl Tune {
    pub fn style(self) -> &'static Style {
        &STYLES[self as usize]
    }
}
