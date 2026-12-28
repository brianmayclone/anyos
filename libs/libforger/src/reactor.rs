//! The core of a nuclear reactor, as the rules of a game: it answers slowly,
//! stays hot for a long time after it was stopped, and forgives nobody who
//! saves on cooling. Rules only, nothing here knows blocks or pictures.

/// Degrees of the water around it when nothing runs.
pub const COLD: f32 = 20.0;
/// Up to here everything is as it should be.
pub const WARM: f32 = 340.0;
/// From here on the fuel breaks.
pub const BREAKS: f32 = 900.0;
/// The most power of one core with all rods out, in kilowatts of heat.
pub const FULL: f32 = 3000.0;
/// What a turbine makes of the heat.
pub const TURNED: f32 = 0.34;
/// Seconds of full power in fresh fuel.
const LASTS: f32 = 7200.0;
/// Warmth one degree needs, in kilowatt seconds.
const MASS: f32 = 160.0;
/// Heat the water carries off for every degree at full flow.
const COOLS: f32 = 11.0;
/// The same through the walls, without any pump.
const LEAKS: f32 = 0.05;
/// Seconds the chain reaction needs to follow the rods.
const FOLLOWS: f32 = 9.0;
/// Share of the power that stays as heat after a stop, and how long.
const AFTER: f32 = 0.1;
const FADES: f32 = 900.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Core {
    pub heat: f32,
    /// Share of full power the chain reaction gives now.
    pub flux: f32,
    /// Heat of what the fuel has split, as a share of full power.
    pub after: f32,
    /// What is left of the fuel, 1 is fresh.
    pub fuel: f32,
    /// How far the rods are in, 1 stops it.
    pub rods: f32,
    /// 0 whole, 1 molten.
    pub damage: f32,
}

/// What is built around the core.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plant {
    /// Share of the full flow of water the running pumps give.
    pub flow: f32,
    /// Heat the turbines can take, in kilowatts.
    pub turbines: f32,
    /// How much of the hull is closed with concrete, 0 to 1.
    pub hull: f32,
    /// Somebody has built the part that lets the rods fall by itself.
    pub guard: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Yield {
    /// Electricity in kilowatts.
    pub power: f32,
    /// Radiation that gets out, 0 none, 1 deadly within a minute.
    pub rays: f32,
    /// The rods have fallen by themselves.
    pub stopped: bool,
    /// The core has just molten.
    pub melted: bool,
}

/// What somebody at the controls should know.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alarm {
    Quiet,
    Hot,
    Breaking,
    Molten,
}

impl Core {
    pub fn fresh() -> Self {
        Self { heat: COLD, flux: 0.0, after: 0.0, fuel: 1.0, rods: 1.0, damage: 0.0 }
    }

    pub fn alarm(&self) -> Alarm {
        match self.heat {
            _ if self.damage >= 1.0 => Alarm::Molten,
            h if h > BREAKS => Alarm::Breaking,
            h if h > WARM + 60.0 || self.damage > 0.0 => Alarm::Hot,
            _ => Alarm::Quiet,
        }
    }

    pub fn step(&mut self, plant: &Plant, dt: f32) -> Yield {
        let mut out = Yield::default();
        // Long steps, as after a pause, are taken in short ones.
        let turns = (dt / 0.25) as u32 + 1;
        for _ in 0..turns.min(400) {
            let part = self.tick(plant, dt / turns as f32);
            out = Yield { stopped: out.stopped | part.stopped, melted: out.melted | part.melted, ..part };
        }
        out
    }

    fn tick(&mut self, plant: &Plant, dt: f32) -> Yield {
        let mut out = Yield::default();
        let whole = self.damage < 1.0;
        if plant.guard && whole && self.rods < 1.0 && self.heat > WARM + 80.0 {
            self.rods = 1.0;
            out.stopped = true;
        }
        // Hot water slows it down, but not enough to save a dry core.
        let brake = 1.0 - ((self.heat - WARM) / 1400.0).clamp(0.0, 0.5);
        let wanted = if whole { (1.0 - self.rods.clamp(0.0, 1.0)) * (self.fuel * 3.0).min(1.0) * brake } else { 0.0 };
        // Falling rods work at once, starting takes patience.
        let pace = if wanted < self.flux { FOLLOWS / 6.0 } else { FOLLOWS };
        self.flux += (wanted - self.flux) * (dt / pace).min(1.0);
        self.after += (self.flux * AFTER - self.after) * (dt / FADES).min(1.0);
        self.fuel = (self.fuel - self.flux * dt / LASTS).max(0.0);

        let over = (self.heat - COLD).max(0.0);
        let carried = over * COOLS * plant.flow.clamp(0.0, 1.0);
        self.heat += ((self.flux + self.after) * FULL - carried - over * LEAKS) * dt / MASS;
        self.heat = self.heat.clamp(COLD, 2800.0);

        // Lukewarm water drives nothing.
        let steam = ((self.heat - 180.0) / 80.0).clamp(0.0, 1.0);
        out.power = carried.min(plant.turbines) * TURNED * steam;
        if self.heat > BREAKS && whole {
            self.damage += (self.heat - BREAKS) / 400.0 * dt / 12.0;
            if self.damage >= 1.0 {
                self.damage = 1.0;
                out.melted = true;
            }
        }
        let open = 1.0 - plant.hull.clamp(0.0, 1.0) * 0.995;
        out.rays = ((self.flux * 0.35 + self.after) * open + self.damage * (0.02 + open)).min(1.0);
        out
    }
}
