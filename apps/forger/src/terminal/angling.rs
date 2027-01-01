//! Fishing on the screen of the old computer. A quiet lake, two rods, and
//! nothing that can be lost.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n::t;

use super::tube::{Tube, HIGH, WIDE};
use super::Press;
use crate::math::sin_cos;

/// Where the water begins and where the bank does.
const WATER: i32 = 74;
const BANK: i32 = 172;
/// Seconds a float stays below.
const BITES: f32 = 1.3;

/// Name, shortest and longest one in centimetres, and how strong it pulls.
const FISH: [(&str, f32, f32, f32); 7] = [
    ("Roach", 14.0, 34.0, 0.5),
    ("Perch", 16.0, 42.0, 0.7),
    ("Bream", 25.0, 62.0, 0.8),
    ("Tench", 22.0, 58.0, 0.95),
    ("Zander", 38.0, 88.0, 1.15),
    ("Carp", 35.0, 94.0, 1.3),
    ("Pike", 45.0, 118.0, 1.45),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    /// The float is on its way to the water, from 0 to 1.
    Flies(f32),
    /// Seconds until something bites, below zero while it does.
    Waits(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Now {
    Quiet,
    /// The rod, the fish, its length, how far it still is, and how tight the
    /// line is.
    Reels { rod: usize, fish: usize, long: f32, far: f32, tight: f32 },
    /// The fish, its length, and how long it is still shown.
    Landed { fish: usize, long: f32, shown: f32 },
}

pub struct Angling {
    lines: [Line; 2],
    now: Now,
    time: f32,
    luck: u32,
    caught: u32,
    longest: f32,
    /// Rings on the water: place and age.
    rings: [Option<([f32; 2], f32)>; 6],
}

impl Default for Angling {
    fn default() -> Self {
        Self::new(1)
    }
}

impl Angling {
    pub fn new(luck: u32) -> Self {
        Self { lines: [Line::Flies(0.0), Line::Flies(-0.6)], now: Now::Quiet, time: 0.0, luck: luck | 1, caught: 0, longest: 0.0, rings: [None; 6] }
    }

    fn dice(&mut self) -> f32 {
        self.luck = self.luck.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.luck >> 8) as f32 / 16_777_216.0
    }

    /// Tip of a rod and the place of its float.
    fn tip(rod: usize) -> [f32; 2] {
        [[112.0, 112.0], [208.0, 110.0]][rod]
    }

    fn float(rod: usize) -> [f32; 2] {
        [[84.0, 128.0], [232.0, 118.0]][rod]
    }

    fn ring(&mut self, at: [f32; 2]) {
        let oldest = (0..self.rings.len()).max_by(|a, b| {
            let age = |i: usize| self.rings[i].map_or(f32::MAX, |r| r.1);
            age(*a).total_cmp(&age(*b))
        });
        self.rings[oldest.unwrap_or(0)] = Some((at, 0.0));
    }

    fn cast(&mut self, rod: usize) {
        self.lines[rod] = Line::Flies(0.0);
    }

    pub fn press(&mut self, press: Press) {
        match &mut self.now {
            Now::Quiet => {
                let rod = match press {
                    Press::Left => 0,
                    Press::Right => 1,
                    // The rod that something is on, if there is one.
                    _ => match self.lines.iter().position(|l| matches!(l, Line::Waits(t) if *t < 0.0)) {
                        Some(rod) => rod,
                        None => return,
                    },
                };
                match self.lines[rod] {
                    Line::Waits(t) if t < 0.0 => {
                        let (a, b) = (self.dice(), self.dice());
                        // Big ones are rare.
                        let fish = ((a * a * 0.6 + a * 0.4) * FISH.len() as f32) as usize % FISH.len();
                        let long = FISH[fish].1 + (FISH[fish].2 - FISH[fish].1) * b * b;
                        self.ring(Self::float(rod));
                        self.now = Now::Reels { rod, fish, long, far: 1.0, tight: 0.35 };
                    }
                    // Too early: the line goes out once more.
                    Line::Waits(_) => self.cast(rod),
                    Line::Flies(_) => {}
                }
            }
            Now::Reels { far, tight, .. } => {
                *far -= 0.05;
                *tight += 0.11;
            }
            Now::Landed { shown, .. } => *shown = shown.min(0.25),
        }
    }

    /// Play by itself, for tests and pictures.
    #[cfg(any(test, feature = "scenes"))]
    pub fn lazily(&mut self) {
        match self.now {
            Now::Quiet if self.lines.iter().any(|l| matches!(l, Line::Waits(t) if *t < -0.4)) => self.press(Press::Up),
            Now::Reels { tight, .. } if tight < 0.7 => self.press(Press::Up),
            _ => {}
        }
    }

    pub fn step(&mut self, passed: f32) {
        self.time += passed;
        for ring in &mut self.rings {
            if let Some((_, age)) = ring {
                *age += passed;
                if *age > 2.4 {
                    *ring = None;
                }
            }
        }
        match self.now {
            Now::Quiet => {
                for rod in 0..2 {
                    match self.lines[rod] {
                        Line::Flies(k) if k + passed * 1.3 >= 1.0 => {
                            self.lines[rod] = Line::Waits(3.0 + 9.0 * self.dice());
                            self.ring(Self::float(rod));
                        }
                        Line::Flies(k) => self.lines[rod] = Line::Flies(k + passed * 1.3),
                        Line::Waits(t) => {
                            let next = t - passed;
                            // It touches the bait before it bites, and only one
                            // does at a time.
                            let other = matches!(self.lines[1 - rod], Line::Waits(t) if t < 0.6);
                            if other && t >= 0.6 && next < 0.6 {
                                self.lines[rod] = Line::Waits(2.5 + 3.0 * self.dice());
                                continue;
                            }
                            if (t > 1.1) != (next > 1.1) || (t > 0.0) != (next > 0.0) {
                                self.ring(Self::float(rod));
                            }
                            self.lines[rod] = Line::Waits(if next < -BITES { 5.0 + 8.0 * self.dice() } else { next });
                        }
                    }
                }
            }
            Now::Reels { rod, fish, long, far, tight } => {
                let pull = FISH[fish].3 * (0.55 + 0.45 * sin_cos(self.time * 2.1 + long).0);
                let far = (far + pull * passed * 0.09).min(1.15);
                let tight = (tight + (pull - 1.0) * passed * 0.55).max(0.0);
                if (self.time * 3.0) as u32 != ((self.time - passed) * 3.0) as u32 {
                    self.ring(self.hooked(rod, far));
                }
                self.now = Now::Reels { rod, fish, long, far, tight };
                if far <= 0.0 {
                    self.caught += 1;
                    self.longest = self.longest.max(long);
                    self.now = Now::Landed { fish, long, shown: 4.0 };
                    self.cast(rod);
                } else if tight >= 1.0 {
                    // It is gone. There are more.
                    self.now = Now::Quiet;
                    self.cast(rod);
                }
            }
            Now::Landed { fish, long, shown } => {
                self.now = if shown > passed { Now::Landed { fish, long, shown: shown - passed } } else { Now::Quiet };
            }
        }
    }

    /// Where a fish on the line is.
    fn hooked(&self, rod: usize, far: f32) -> [f32; 2] {
        let [x, y] = Self::float(rod);
        let near = [[118.0, 164.0], [202.0, 164.0]][rod];
        let k = far.clamp(0.0, 1.0);
        [near[0] + (x - near[0]) * k + sin_cos(self.time * 1.7).0 * 16.0 * k, near[1] + (y - near[1]) * k]
    }

    pub fn draw(&self, tube: &mut Tube) {
        self.lake(tube);
        for ring in self.rings.iter().flatten() {
            let ([x, y], age) = *ring;
            let light = (150.0 * (1.0 - age / 2.4)) as u8;
            for i in 0..40 {
                let (s, c) = sin_cos(i as f32 / 40.0 * core::f32::consts::TAU);
                tube.point((x + c * (3.0 + age * 9.0)) as i32, (y + s * (1.0 + age * 3.0)) as i32, light);
            }
        }
        for rod in 0..2 {
            self.rod(tube, rod);
        }
        self.words(tube);
    }

    fn lake(&self, tube: &mut Tube) {
        // The other bank with its trees, and their picture in the water.
        for x in 0..WIDE as i32 {
            let f = x as f32;
            let wave = |a: f32, b: f32| sin_cos(f * a + b).0;
            let tall = (13.0 + 5.0 * wave(0.031, 1.0) + 3.0 * wave(0.083, 2.0) + 3.0 * wave(0.71, 0.3).abs() * wave(0.19, 0.0).abs()) as i32;
            for y in 0..tall {
                if (x + y) % 2 == 0 || y == tall - 1 {
                    tube.point(x, WATER - 1 - y, if y == tall - 1 { 130 } else { 62 });
                }
                let shift = (sin_cos(self.time * 1.3 + y as f32 * 0.9).0 * 1.6) as i32;
                if (x + y * 2) % 4 == 0 {
                    tube.point(x + shift, WATER + 1 + y, 40);
                }
            }
            tube.point(x, WATER, 120);
        }
        // The sun is low.
        for y in -11..=11i32 {
            for x in -11..=11i32 {
                if x * x + y * y <= 121 && 38 + y < 48 {
                    tube.point(160 + x, 38 + y, 210);
                }
            }
        }
        for i in 0..64 {
            let own = (i * 2_654_435 + 7_919) % 100_003;
            let (x, y) = (own % 320, WATER + 6 + (own / 320) % (BANK - WATER - 8));
            let long = 2 + (y - WATER) / 12;
            let light = sin_cos(self.time * 0.9 + own as f32).0;
            if light > 0.1 {
                let below = (x - 160).abs() < 16;
                tube.fill(x, y, if below { long * 2 } else { long }, 1, (light * if below { 170.0 } else { 80.0 }) as u8);
            }
        }
        // Grass on this side.
        for x in 0..WIDE as i32 {
            let own = (x * 7919) % 101;
            let tall = 2 + own % 7;
            for y in 0..HIGH as i32 - BANK + tall {
                let edge = y >= HIGH as i32 - BANK;
                if edge || (x * 3 + y * 5) % 7 == 0 {
                    tube.point(x, HIGH as i32 - 1 - y, if edge { 110 } else { 50 });
                }
            }
        }
    }

    fn rod(&self, tube: &mut Tube, rod: usize) {
        let foot = [[140.0, 186.0], [180.0, 186.0]][rod];
        let mut tip = Self::tip(rod);
        let mut float = Self::float(rod);
        let mut shown = true;
        match (self.now, self.lines[rod]) {
            (Now::Reels { rod: r, far, tight, .. }, _) if r == rod => {
                float = self.hooked(rod, far);
                shown = false;
                tip[0] += (float[0] - tip[0]) * 0.2 * tight;
                tip[1] += 16.0 * tight;
            }
            (_, Line::Flies(k)) => {
                let k = k.max(0.0);
                float = [tip[0] + (float[0] - tip[0]) * k, tip[1] + (float[1] - tip[1]) * k - 46.0 * k * (1.0 - k)];
            }
            (_, Line::Waits(t)) => {
                float[1] += if t < 0.0 { 5.0 } else if t < 1.1 { 1.5 + sin_cos(t * 24.0).0 * 1.5 } else { sin_cos(self.time * 1.4 + rod as f32).0 * 0.8 };
                shown = t >= 0.0;
                if t < 0.0 {
                    tip[1] += 5.0;
                }
            }
        }
        // It bends towards the tip.
        let mut last = foot;
        for i in 1..=8 {
            let k = i as f32 / 8.0;
            let straight = Self::tip(rod);
            let at = [foot[0] + (straight[0] - foot[0]) * k + (tip[0] - straight[0]) * k * k * k, foot[1] + (straight[1] - foot[1]) * k + (tip[1] - straight[1]) * k * k * k];
            for wide in 0..if i < 4 { 2 } else { 1 } {
                tube.line([last[0] + wide as f32, last[1]], [at[0] + wide as f32, at[1]], 235);
            }
            last = at;
        }
        // The line hangs a little.
        let mut last = tip;
        for i in 1..=12 {
            let k = i as f32 / 12.0;
            let sag = if shown { 10.0 * k * (1.0 - k) } else { 0.0 };
            let at = [tip[0] + (float[0] - tip[0]) * k, tip[1] + (float[1] - tip[1]) * k + sag];
            tube.line(last, at, 95);
            last = at;
        }
        let (x, y) = (float[0] as i32, float[1] as i32);
        if shown {
            tube.fill(x - 1, y - 6, 3, 4, 255);
            tube.fill(x, y - 9, 1, 3, 200);
            tube.fill(x - 2, y - 2, 5, 2, 170);
        } else {
            tube.fill(x - 3, y, 7, 1, 230);
        }
    }

    fn words(&self, tube: &mut Tube) {
        tube.text(8, 6, 1, 190, &said("Fish: {}", self.caught));
        if self.longest > 0.0 {
            let text = said("Longest: {} cm", self.longest as u32);
            tube.text(WIDE as i32 - 8 - Tube::wide(&text, 1), 6, 1, 190, &text);
        }
        match self.now {
            Now::Reels { tight, .. } => {
                // How tight the line is.
                let x = WIDE as i32 / 2 - 41;
                tube.fill(x, 6, 82, 7, 90);
                tube.fill(x + 1, 7, 80, 5, 0);
                tube.fill(x + 1, 7, (tight.clamp(0.0, 1.0) * 80.0) as i32, 5, if tight > 0.75 { 255 } else { 170 });
            }
            Now::Landed { fish, long, .. } => {
                let text = format!("{} {} cm", word(FISH[fish].0), long as u32);
                let w = Tube::wide(&text, 2);
                let (x, y) = (WIDE as i32 / 2, 78);
                tube.fill(x - w.max(110) / 2 - 11, y - 9, w.max(110) + 22, 74, 150);
                tube.fill(x - w.max(110) / 2 - 10, y - 8, w.max(110) + 20, 72, 0);
                shape(tube, x as f32, y as f32 + 17.0, 24.0 + long * 0.26, fish);
                tube.text(x - w / 2, y + 42, 2, 240, &text);
            }
            Now::Quiet => {}
        }
    }
}

/// Words in the language of the player, if this machine has the letters.
fn word(text: &'static str) -> &'static str {
    let own = t(text);
    if Tube::knows(own) { own } else { text }
}

fn said(text: &'static str, number: u32) -> String {
    word(text).replacen("{}", &format!("{number}"), 1)
}

/// A fish from the side.
fn shape(tube: &mut Tube, x: f32, y: f32, half: f32, fish: usize) {
    // How high it is, and where the fin on its back begins.
    let (high, fin) = [(0.3, 0.0), (0.33, -0.3), (0.42, 0.0), (0.33, 0.0), (0.22, -0.35), (0.38, -0.2), (0.17, 0.5)][fish];
    let steps = (half * 2.0) as i32;
    for i in 0..=steps {
        let k = i as f32 / steps as f32 * 2.0 - 1.0;
        let up = high * half * crate::math::sqrt((1.0 - k * k).max(0.0)) * (1.0 - 0.25 * k);
        let px = x + k * half;
        for h in -(up as i32)..=up as i32 {
            let rim = h.abs() >= up as i32 - 1;
            let scales = (i + h) % 3 == 0;
            tube.point(px as i32, (y + h as f32) as i32, if rim { 235 } else if scales && k > -0.6 { 130 } else { 60 });
        }
        if (fin..fin + 0.45).contains(&k) {
            tube.line([px, y - up], [px + 3.0, y - up - half * 0.12], 190);
        }
        // Stripes of a perch and a zander.
        if matches!(fish, 1 | 4) && k > -0.5 && i % 9 < 2 {
            tube.line([px, y - up], [px, y + up * 0.4], 210);
        }
    }
    for i in 0..=8 {
        let v = (i as f32 / 8.0 - 0.5) * half * 0.62;
        tube.line([x + half * 0.93, y], [x + half * 1.25, y + v], 190);
    }
    tube.fill((x - half * 0.74) as i32, (y - high * half * 0.22) as i32, 2, 2, 255);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Play for a while: strike when a float is gone, and give the line rest.
    #[test]
    fn who_waits_catches_something() {
        let mut game = Angling::new(9);
        let mut tube = Tube::new();
        for i in 0..60 * 240 {
            game.step(1.0 / 60.0);
            if i % 6 == 0 {
                game.lazily();
            }
            if i % 50 == 0 {
                game.draw(&mut tube);
            }
        }
        assert!(game.caught >= 5, "{}", game.caught);
        assert!(game.longest > 14.0);
    }

    #[test]
    fn too_much_haste_loses_a_fish_and_nothing_else() {
        let mut game = Angling::new(4);
        for _ in 0..60 * 60 {
            game.step(1.0 / 60.0);
            if game.lines.iter().any(|l| matches!(l, Line::Waits(t) if *t < 0.0)) || matches!(game.now, Now::Reels { .. }) {
                (0..8).for_each(|_| game.press(Press::Up));
            }
        }
        assert_eq!(game.caught, 0);
        assert!(FISH.iter().all(|f| Tube::knows(word(f.0))));
    }
}
