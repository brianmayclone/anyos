//! The old steam engine of an airship, heard by those who fly behind it: two
//! cylinders that puff four times a turn, valves that clack, a flywheel, gears
//! and a propeller that beats the air. It takes a while to come up to speed.

use alloc::vec::Vec;

use super::deeds;
use super::voice::{sine, Dice, Low, Noise, Voice, Wave};
use super::RATE;

/// Turns of the crank a second, at rest and at full speed.
const TURNS: [f32; 2] = [1.3, 3.1];
/// Turns of the wings of the propeller for each one of the crank.
const GEAR: f32 = 4.0;
/// Teeth that meet in one turn.
const TEETH: f32 = 76.0;

pub struct Engine {
    dice: Dice,
    level: f32,
    drive: f32,
    /// Crank, propeller and teeth, 0 to 1.
    turns: [f32; 3],
    stroke: u32,
    filters: [Low; 5],
    voices: Vec<Voice>,
    /// Seconds until ropes creak, and whether steam was let off already.
    creak: f32,
    eased: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Engine { dice: Dice(19), level: 0.0, drive: 0.0, turns: [0.0; 3], stroke: 0, filters: Default::default(), voices: Vec::new(), creak: 0.0, eased: false }
    }
}

impl Engine {
    /// How near it is and how hard it works, both 0 to 1.
    pub fn step(&mut self, dt: f32, near: f32, drive: f32) {
        self.voices.retain(|v| !v.over());
        if near > 0.0 && self.level < 0.001 {
            // The telegraph rings, a valve opens and the wheel begins to move.
            (self.drive, self.turns, self.stroke, self.creak, self.eased) = (0.0, [0.0; 3], 0, 0.5, false);
            self.voices.clear();
            for at in [0.0, 0.17] {
                self.voices.push(Voice::new(Wave::Bell, 1560.0, 0.11, 0.7, at).side(-0.2));
                self.voices.push(Voice::new(Wave::Bell, 2330.0, 0.05, 0.4, at).side(-0.2));
            }
            self.voices.push(Voice::new(Wave::Hiss, 2600.0, 0.12, 1.0, 0.15).swell(0.1).side(0.3));
        }
        self.level += (near - self.level) * (dt * 4.0).min(1.0);
        if near <= 0.0 && self.level < 0.001 {
            self.level = 0.0;
            return;
        }
        if self.drive > drive + 0.1 && !self.eased {
            // Less steam is needed now, the rest goes overboard.
            self.eased = true;
            deeds::valve(&mut self.dice, 0, &mut self.voices);
        }
        self.drive += (drive - self.drive) * (dt * 2.2).min(1.0);
        self.creak -= dt;
        if self.creak <= 0.0 {
            self.creak = self.dice.between(0.7, 1.6);
            deeds::creak(&mut self.dice, 0, &mut self.voices);
        }
        let stroke = (self.turns[0] * 4.0) as u32;
        if stroke != self.stroke {
            self.stroke = stroke;
            // The gear of the valves, worn a little differently at each end.
            let f = [1130.0, 890.0, 1210.0, 940.0][stroke as usize % 4] * self.dice.between(0.98, 1.02);
            self.voices.push(Voice::new(Wave::Bell, f, 0.042, 0.09, 0.0).side(0.3));
            self.voices.push(Voice::new(Wave::Wood, 310.0, 0.050, 0.05, 0.0).side(-0.3));
            if stroke == 0 {
                self.voices.push(Voice::new(Wave::Drum, 58.0, 0.20, 0.22, 0.0));
            }
        }
    }

    pub fn sample(&mut self, noise: &mut Noise) -> [f32; 2] {
        if self.level <= 0.0 {
            return [0.0; 2];
        }
        let crank = TURNS[0] + (TURNS[1] - TURNS[0]) * self.drive;
        for (t, f) in self.turns.iter_mut().zip([crank, crank * GEAR, crank * TEETH]) {
            *t += f / RATE;
            *t -= if *t >= 1.0 { 1.0 } else { 0.0 };
        }
        let [turn, wing, teeth] = self.turns;
        let f = &mut self.filters;
        let white = noise.next();
        // Steam leaves the funnel: hard at first, then it dies away.
        let b = turn * 4.0 % 1.0;
        let hard = [1.0, 0.72, 0.88, 0.66][(turn * 4.0) as usize % 4];
        let puff = (1.0 - b) * (1.0 - b) * (b * 14.0).min(1.0) * hard;
        let steam = (f[0].pass(white, 0.15 + 0.10 * self.drive) - f[1].pass(white, 0.025)) * (0.05 + 0.75 * puff) * (0.65 + 0.35 * self.drive);
        // The wings press the air together, softly and in time.
        let beat = 0.5 + 0.5 * sine(wing);
        let air = (f[2].pass(white, 0.055) - f[3].pass(white, 0.008)) * beat * beat * 0.75 * self.drive;
        // Gears sing with the load, an old bearing makes them waver.
        let gears = (sine(teeth) + sine(teeth * 2.0 % 1.0) * 0.5) * 0.020 * self.drive * (0.75 + 0.25 * sine(turn));
        let body = f[4].pass(steam, 0.03) * 1.2;
        let mut out = [steam * 1.1 + air * 0.8 + gears + body, steam * 0.9 + air * 1.2 + gears + body];
        for v in &mut self.voices {
            let s = v.next(noise);
            out = [out[0] + s[0], out[1] + s[1]];
        }
        out.map(|v| v * self.level)
    }
}
