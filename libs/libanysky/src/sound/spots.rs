//! What is to be heard inside the building the player has chosen. Each spot
//! has beds, which sound all the time, and deeds, which happen now and then
//! or in time with a machine. `sheets` holds what each spot is made of.

use alloc::vec::Vec;

use super::sheets;
use super::voice::{sine, Dice, Low, Noise, Voice};
use super::RATE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Spot {
    Heart, Depot, Dock, Home, Water, Wheel, Bubbles, Kitchen, Bakery, Press, Scrap, Furnace, Shop, Loom, Smith,
    Boiler, Turbine, Mill, Spark, Bench, Radio, Synths, Lab, Station, Engine, Field, Garden, Drones, Yard, Relays,
    Cards, Pad, Frost, Fusion, Tavern, Bath, Makers, Cinema, Stars, Lamp, Fountain, Clock, Square,
}
pub const SPOTS: [Spot; 43] = {
    use Spot::*;
    [
        Heart, Depot, Dock, Home, Water, Wheel, Bubbles, Kitchen, Bakery, Press, Scrap, Furnace, Shop, Loom, Smith,
        Boiler, Turbine, Mill, Spark, Bench, Radio, Synths, Lab, Station, Engine, Field, Garden, Drones, Yard, Relays,
        Cards, Pad, Frost, Fusion, Tavern, Bath, Makers, Cinema, Stars, Lamp, Fountain, Clock, Square,
    ]
};

#[derive(Clone, Copy)]
pub enum Bed {
    /// Noise between two filters, from dull to bright: `high` lets through,
    /// `low` takes away. It swells `beat` times a second by the part `deep`.
    Air { high: f32, low: f32, loud: f32, beat: f32, deep: f32 },
    /// A tone that swells in the same way.
    Hum { pitch: f32, loud: f32, beat: f32, deep: f32 },
}

pub struct Deed {
    /// Seconds from one to the next, and how uneven they are, 0 to 1.
    pub every: f32,
    pub loose: f32,
    /// Gets a number that counts up.
    pub make: fn(&mut Dice, u32, &mut Vec<Voice>),
}

pub struct Sheet {
    pub loud: f32,
    /// What is left of the music meanwhile.
    pub music: f32,
    pub beds: &'static [Bed],
    pub deeds: &'static [Deed],
}

pub const BEDS: usize = 4;
pub const DEEDS: usize = 5;
/// Seconds to fade out and in.
const OUT: f32 = 0.45;
const IN: f32 = 0.8;
const VOICES: usize = 56;

pub struct Place {
    dice: Dice,
    spot: Option<Spot>,
    much: f32,
    /// Machines that stand leave only the room around them.
    busy: f32,
    voices: Vec<Voice>,
    filters: [[Low; 2]; BEDS],
    turns: [[f32; 2]; BEDS],
    waits: [f32; DEEDS],
    counts: [u32; DEEDS],
}

impl Default for Place {
    fn default() -> Self {
        Place {
            dice: Dice(41), spot: None, much: 0.0, busy: 1.0, voices: Vec::new(), filters: Default::default(), turns: [[0.0; 2]; BEDS], waits: [0.0; DEEDS], counts: [0; DEEDS],
        }
    }
}

impl Place {
    /// `spot` is what the player has chosen, `busy` whether anything goes on.
    pub fn step(&mut self, dt: f32, spot: Option<Spot>, busy: bool) {
        self.voices.retain(|v| !v.over());
        if spot != self.spot {
            self.much -= dt / OUT;
            if self.much <= 0.0 {
                (self.spot, self.much, self.busy) = (spot, 0.0, if busy { 1.0 } else { 0.0 });
                self.voices.clear();
                self.filters = Default::default();
                self.counts = [0; DEEDS];
                for w in &mut self.waits {
                    *w = self.dice.between(0.02, 0.35);
                }
            }
        } else {
            self.much = (self.much + dt / IN).min(1.0);
        }
        self.busy += (if busy { 1.0 } else { 0.0 } - self.busy) * (dt * 2.0).min(1.0);
        let Some(spot) = self.spot else { return };
        if !busy {
            return;
        }
        for (i, deed) in sheets::sheet(spot).deeds.iter().enumerate() {
            self.waits[i] -= dt;
            if self.waits[i] <= 0.0 {
                self.waits[i] += deed.every * (1.0 + deed.loose * self.dice.between(-0.9, 0.9));
                (deed.make)(&mut self.dice, self.counts[i], &mut self.voices);
                self.counts[i] = self.counts[i].wrapping_add(1);
            }
        }
        self.voices.truncate(VOICES);
    }

    /// How much there is of a spot, and what it leaves of the music.
    pub fn much(&self) -> f32 {
        if self.spot.is_some() { self.much } else { 0.0 }
    }
    pub fn music(&self) -> f32 {
        let left = self.spot.map_or(1.0, |s| sheets::sheet(s).music);
        1.0 - (1.0 - left) * self.much() * self.busy
    }

    pub fn sample(&mut self, noise: &mut Noise) -> [f32; 2] {
        let Some(spot) = self.spot else { return [0.0; 2] };
        const DT: f32 = 1.0 / RATE;
        let sheet = sheets::sheet(spot);
        let mut out = [0.0; 2];
        for (i, bed) in sheet.beds.iter().enumerate() {
            let turns = &mut self.turns[i];
            let mut turn = |n: usize, f: f32| {
                turns[n] += f * DT;
                turns[n] -= if turns[n] >= 1.0 { 1.0 } else { 0.0 };
                turns[n]
            };
            let v = match *bed {
                Bed::Air { high, low, loud, beat, deep } => {
                    let swell = 1.0 - deep * (0.5 + 0.5 * sine(turn(0, beat)));
                    let v = self.filters[i][0].pass(noise.next(), high);
                    (v - self.filters[i][1].pass(v, low)) * loud * swell
                }
                Bed::Hum { pitch, loud, beat, deep } => {
                    let swell = 1.0 - deep * (0.5 + 0.5 * sine(turn(0, beat)));
                    sine(turn(1, pitch)) * loud * swell
                }
            } * (0.25 + 0.75 * self.busy);
            // Beds lie side by side.
            let side = [-0.25, 0.3, 0.0, 0.15][i % 4];
            out = [out[0] + v * (1.0 - side), out[1] + v * (1.0 + side)];
        }
        for v in &mut self.voices {
            let s = v.next(noise);
            out = [out[0] + s[0], out[1] + s[1]];
        }
        let much = self.much * self.much * sheet.loud;
        out.map(|v| v * much)
    }
}
