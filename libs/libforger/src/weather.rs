//! Seasons, clouds, rain and snow. A few numbers that change slowly. The
//! renderer reads them, saves and guests carry them on.

use crate::math::{sin_cos, Random};

/// Seconds a season lasts, four days of the usual length.
pub const SEASON: f32 = 2400.0;
/// Waves of a fine day.
const CALM: f32 = 0.07;
/// Snow lies this thick at least once winter has settled.
const WINTER_COVER: f32 = 0.45;
/// Seconds a storm front needs from the horizon to cover all of the sky, and
/// to be gone again.
const ARRIVES: f32 = 100.0;
const LEAVES: f32 = 55.0;
/// Part of its way after which rain and gale begin.
const BREAKS: f32 = 0.6;
/// Seconds one sees a storm coming before it breaks.
pub const APPROACH: f32 = ARRIVES * BREAKS;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Clear,
    Cloudy,
    /// Snow in winter.
    Rain,
    Storm,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Clear, Kind::Cloudy, Kind::Rain, Kind::Storm];

    pub fn from_u8(n: u8) -> Option<Kind> {
        Self::ALL.get(n as usize).copied()
    }
}

#[derive(Clone)]
pub struct Weather {
    /// 0 is the beginning of spring, 1 of summer, 2 of autumn, 3 of winter.
    pub season: f32,
    pub kind: Kind,
    /// Seconds until the weather changes.
    left: f32,
    /// Way of a storm front: 0 is none, at 1 it covers the sky, at 2 its end
    /// has passed.
    pub front: f32,
    /// Level direction it comes from.
    pub from: [f32; 2],
    /// How much of the sky is covered, 0 to 1.
    pub cloud: f32,
    /// Strength of rain or snowfall.
    pub fall: f32,
    /// Part of the fall that is snow.
    pub flakes: f32,
    pub wet: f32,
    pub snow: f32,
    /// Stage of the rivers: 0 as usual, 1 at high water, -1 after a drought.
    pub stage: f32,
    /// A flood holds the rivers at high water, whatever the season.
    pub crest: bool,
    /// Strength of the waves, 0 to 1. The sea needs a while to follow the wind.
    pub waves: f32,
    /// Light of a flash of lightning, fades quickly.
    pub flash: f32,
    random: Random,
}

fn toward(value: &mut f32, goal: f32, step: f32) {
    *value += (goal - *value).clamp(-step, step);
}

impl Weather {
    pub fn new(seed: u32) -> Self {
        Self {
            season: 1.15,
            kind: Kind::Clear,
            left: 240.0,
            front: 0.0,
            from: [-1.0, 0.0],
            cloud: 0.12,
            fall: 0.0,
            flakes: 0.0,
            wet: 0.0,
            snow: 0.0,
            stage: 0.0,
            crest: false,
            waves: CALM,
            flash: 0.0,
            random: Random(seed ^ 0x5EA5_0125),
        }
    }

    /// 0 in the warm half of the year, 1 in deep winter.
    pub fn cold(&self) -> f32 {
        // Frost begins shortly before winter and ends shortly after.
        let inside = (self.season - 2.85).min(4.1 - self.season).max(0.1 - self.season);
        (inside * 6.0).clamp(0.0, 1.0)
    }

    /// Centimetres of ice on shallow water. It grows until the middle of
    /// winter and is gone some time after the thaw begins.
    pub fn frost(&self) -> f32 {
        const MOST: f32 = 34.0;
        let grows = (self.season - 2.9) * 55.0;
        let melts = MOST * (1.0 - self.season / 0.3);
        if self.season < 1.0 { melts.max(0.0) } else { grows.clamp(0.0, MOST) }
    }

    pub fn season_name(&self) -> &'static str {
        ["Spring", "Summer", "Autumn", "Winter"][self.season as usize % 4]
    }

    pub fn name(&self) -> &'static str {
        match self.kind {
            Kind::Clear => "clear",
            Kind::Cloudy => "cloudy",
            Kind::Rain if self.cold() > 0.5 => "snowfall",
            Kind::Rain => "rain",
            Kind::Storm if self.cold() > 0.5 => "snowstorm",
            Kind::Storm => "thunderstorm",
        }
    }

    /// Take over what was saved or what a server says.
    pub fn set(&mut self, season: f32, kind: Kind, wet: f32, snow: f32) {
        self.season = season.clamp(0.0, 3.9999);
        self.kind = kind;
        self.wet = wet.clamp(0.0, 1.0);
        self.snow = snow.clamp(0.0, 1.0);
    }

    /// Jump to the middle of a season without interrupting the current weather.
    pub fn change_season(&mut self, index: usize) {
        self.season = index as f32 + 0.5;
        self.snow = WINTER_COVER * self.cold();
    }

    /// This weather comes now and stays for some seconds.
    pub fn brew(&mut self, kind: Kind, seconds: f32) {
        (self.kind, self.left) = (kind, seconds);
    }

    /// Jump there at once, for a loaded world and for pictures.
    pub fn settle(&mut self) {
        self.front = (self.kind == Kind::Storm) as u8 as f32;
        let (cloud, fall) = self.goal();
        (self.cloud, self.fall, self.flakes) = (cloud, fall, self.cold());
        self.waves = self.sea();
    }

    /// Where the air goes near the ground, a gale is 1 long. It mostly comes
    /// from the west, veers within minutes and blows in gusts. The date alone
    /// decides, so everybody in a game feels the same.
    pub fn wind(&self) -> [f32; 2] {
        // Whole turns in a year, for a smooth new year.
        let wave = |turns: f32| sin_cos(self.season * core::f32::consts::FRAC_PI_2 * turns).0;
        let way = wave(15.0) * 0.7 + wave(37.0) * 0.4;
        let gust = 1.0 + (wave(410.0) + wave(633.0)) * 0.12;
        let strength = (0.3 + 0.12 * self.cloud + 0.5 * self.fall) * gust;
        let (s, c) = sin_cos(way);
        [c * strength, s * strength]
    }

    /// Blocks the rivers stand above their usual level.
    pub fn rise(&self) -> f32 {
        self.stage * if self.stage > 0.0 { 0.9 } else { 0.35 }
    }

    /// A storm that has arrived, not one that is only seen.
    pub fn storms(&self) -> bool {
        self.kind == Kind::Storm && self.front >= BREAKS
    }

    /// Where the front begins and ends in the sky, in the measure of `arch`.
    pub fn edges(&self) -> [f32; 2] {
        // It creeps up from the horizon, is quick overhead and slow again.
        let at = |way: f32| {
            let near = way.min(1.0 - way).max(0.0);
            let up = near * crate::math::sqrt(near * 2.0);
            let up = if way < 0.5 { up } else { 1.0 - up };
            sin_cos((0.5 - up) * core::f32::consts::PI).0 * (1.05 + 0.15 * way)
        };
        if self.front <= 0.0 { [9.0, 9.0] } else if self.front <= 1.0 { [at(self.front), 9.0] } else { [-9.0, at(self.front - 1.0)] }
    }

    /// 1 at the horizon the front comes from, 0 overhead, -1 at the other
    /// one. The sky draws the same in its shader.
    pub fn arch(&self, [x, y, z]: [f32; 3]) -> f32 {
        let along = x * self.from[0] + z * self.from[1];
        let aside = x * self.from[1] - z * self.from[0];
        let up = y.max(0.0) + 0.03;
        along / crate::math::sqrt(along * along + up * up + 0.3 * aside * aside)
    }

    /// How much the front hides of a place in the sky.
    pub fn hides(&self, place: [f32; 3]) -> f32 {
        let (at, [lead, trail]) = (self.arch(place), self.edges());
        ((at - lead) * 4.0 + 0.5).clamp(0.0, 1.0) * ((trail - at) * 3.0 + 0.5).clamp(0.0, 1.0)
    }

    /// Darkness below a storm, 0 to 1.
    pub fn gloom(&self) -> f32 {
        self.hides([0.0, 1.0, 0.0])
    }

    fn travel(&mut self, dt: f32) {
        if self.kind == Kind::Storm && self.front <= 1.0 {
            if self.front <= 0.0 {
                let [x, z] = self.wind();
                let far = crate::math::sqrt(x * x + z * z).max(0.001);
                self.from = [-x / far, -z / far];
            }
            self.front = (self.front + dt / ARRIVES).min(1.0);
        } else if self.front > 0.0 {
            self.front += dt / LEAVES;
            if self.front >= 2.0 {
                self.front = 0.0;
            }
        }
    }

    /// How dark the ground is from rain. It soaks up the first drops and dries
    /// last, after the puddles, which follow `wet` itself.
    pub fn damp(&self) -> f32 {
        (self.wet * 2.5).min(1.0)
    }

    /// Warm enough for snow to get wet and slide.
    pub fn thaws(&self) -> bool {
        self.cold() < 0.5 && self.flakes < 0.5
    }

    /// Rain fills the rivers within minutes, they need longer to fall.
    fn swell(&mut self, rain: f32, dt: f32) {
        let melts = self.snow > 0.05 && self.cold() < 0.5;
        let summer = (0.9..2.2).contains(&self.season);
        let (goal, step) = if rain > 0.1 && self.stage < rain {
            (rain, rain / 130.0)
        } else if melts && self.stage < 0.45 {
            (0.45, 1.0 / 200.0)
        } else if summer && self.wet < 0.05 && self.stage <= 0.0 {
            (-1.0, 1.0 / 900.0)
        } else {
            (0.0, 1.0 / 300.0)
        };
        toward(&mut self.stage, goal, dt * step);
    }

    fn sea(&self) -> f32 {
        match self.kind {
            Kind::Clear => CALM,
            Kind::Cloudy => 0.14,
            Kind::Rain => 0.32,
            // The wind runs ahead of the front.
            Kind::Storm => 0.25 + 0.75 * ((self.front - 0.3) * 2.0).clamp(0.0, 1.0),
        }
    }

    fn goal(&self) -> (f32, f32) {
        match self.kind {
            Kind::Clear => (0.12, 0.0),
            Kind::Cloudy => (0.6, 0.0),
            Kind::Rain => (0.85, 0.6),
            // Until the front is overhead the sky before it stays open.
            Kind::Storm if self.front < 0.45 => (self.cloud.max(0.35), 0.0),
            Kind::Storm => (1.0, self.storms() as u8 as f32),
        }
    }

    /// `led` leaves the choice of the weather to a server.
    pub fn step(&mut self, dt: f32, led: bool) {
        self.season = (self.season + dt / SEASON) % 4.0;
        self.left -= dt;
        let sea = self.sea();
        toward(&mut self.waves, sea, dt / 30.0);
        if self.left <= 0.0 && !led {
            let n = self.random.unit();
            let wet = [0.38, 0.22, 0.45, 0.42][self.season as usize % 4];
            self.kind = if n < wet * 0.72 {
                Kind::Rain
            } else if n < wet {
                Kind::Storm
            } else if n < wet + 0.25 {
                Kind::Cloudy
            } else {
                Kind::Clear
            };
            self.left = 90.0 + self.random.unit() * 210.0 + if self.kind == Kind::Storm { APPROACH } else { 0.0 };
        }
        self.travel(dt);
        let (cloud, fall) = self.goal();
        let cold = self.cold();
        toward(&mut self.cloud, cloud, dt / 25.0);
        // It rains only out of closed clouds.
        toward(&mut self.fall, if self.cloud > 0.55 { fall } else { 0.0 }, dt / 12.0);
        toward(&mut self.flakes, cold, dt / 20.0);
        let rain = self.fall * (1.0 - self.flakes);
        let falling = self.fall * self.flakes;
        toward(&mut self.wet, if rain > 0.1 { 1.0 } else { 0.0 }, dt * if rain > 0.1 { rain / 25.0 } else { 0.007 });
        if falling > 0.05 {
            toward(&mut self.snow, 1.0, dt * falling / 60.0);
        } else {
            // Rain and warmth melt it.
            let floor = WINTER_COVER * cold;
            let speed = if self.snow > floor { (1.0 - cold) * (0.012 + rain * 0.03) + 0.001 } else { 0.01 };
            toward(&mut self.snow, floor, dt * speed);
        }
        if self.crest {
            toward(&mut self.stage, 1.0, dt / 60.0);
        } else {
            self.swell(rain, dt);
        }
        self.flash = (self.flash - dt * 5.0).max(0.0);
        if self.kind == Kind::Storm && self.fall > 0.6 && self.flakes < 0.5 && self.random.unit() < dt * 0.14 {
            self.flash = 0.7 + self.random.unit() * 0.6;
        }
        // Sheet lightning in a front that is still far away.
        if (0.18..BREAKS).contains(&self.front) && self.flakes < 0.5 && self.random.unit() < dt * 0.13 {
            self.flash = 0.24 + self.random.unit() * 0.18;
        }
    }

    /// Colour and strength of the tone over green ground, then over leaves.
    pub fn tones(&self) -> [[f32; 4]; 2] {
        const GRASS: [[f32; 4]; 4] = [[0.62, 1.25, 0.30, 0.35], [0.9, 1.1, 0.3, 0.0], [1.35, 1.05, 0.34, 0.6], [1.0, 0.92, 0.55, 0.65]];
        const LEAVES: [[f32; 4]; 4] = [[0.80, 1.30, 0.36, 0.45], [0.7, 1.1, 0.3, 0.0], [2.05, 0.78, 0.14, 0.92], [1.10, 0.78, 0.48, 0.85]];
        // Each season is purest in its middle.
        let at = self.season + 3.5;
        let (i, k) = (at as usize, at % 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        [GRASS, LEAVES].map(|t| core::array::from_fn(|c| t[i % 4][c] + (t[(i + 1) % 4][c] - t[i % 4][c]) * k))
    }
}
