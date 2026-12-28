//! The Tokamak, as the rules of a game: coils that have to be very cold hold
//! a gas so hot that it burns like a sun. It can never melt like a reactor,
//! but it is hard to light, and it breaks off as soon as somebody asks for
//! too much. Rules only, nothing here knows blocks or pictures.

/// The coils in kelvin when nobody cools them, and at their coldest.
pub const WARM: f32 = 293.0;
const COLDEST: f32 = 4.0;
/// Below this the coils carry any current.
pub const CARRIES: f32 = 20.0;
/// Million degrees at which the gas burns best.
pub const BEST: f32 = 150.0;
/// Kilowatts of heat at that point with the full amount of gas.
pub const FULL: f32 = 16000.0;
/// What turbines make of the heat.
pub const TURNED: f32 = 0.34;
/// Share of the heat that stays in the gas.
const STAYS: f32 = 0.2;
/// Kilowatt seconds for one million degrees of all the gas.
const MASS: f32 = 80.0;
/// Seconds the full field keeps the heat together.
const KEEPS: f32 = 5.0;
/// Pressure the full field holds, 1 is all the gas at its best heat.
const HOLDS: f32 = 1.1;
/// Seconds of full power in a full tank.
const LASTS: f32 = 3600.0;
/// Seconds the current of the coils and the gas need for their whole way.
const RAMP: f32 = 25.0;
const FLOWS: f32 = 10.0;

/// What somebody at the panel asks for, each from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Wish {
    pub field: f32,
    pub gas: f32,
    pub heating: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ring {
    /// Kelvin of the coils.
    pub cold: f32,
    pub field: f32,
    pub gas: f32,
    /// Million degrees of the gas.
    pub heat: f32,
    /// Heavy water in the tank, 1 is full.
    pub fuel: f32,
    /// 0 is a whole wall, at 1 a part of the ring breaks.
    pub wear: f32,
}

/// What is built around the middle.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Build {
    /// Shares of the ring and of its coils.
    pub vessel: f32,
    pub coils: f32,
    /// Share of the cold the running coolers give.
    pub cooling: f32,
    /// Kilowatts the running heaters can give.
    pub heaters: f32,
    /// Share of the water that takes the heat from the wall.
    pub flow: f32,
    /// Heat the turbines can take.
    pub turbines: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Event {
    /// It burns by itself.
    Lights = 1,
    /// The coils got warm and lost their current at once.
    Quench = 2,
    /// The gas has touched the wall.
    BreaksOff = 3,
    /// A part of the ring is gone.
    Cracks = 4,
}

impl Event {
    /// The event with this number, as it travels to guests.
    pub fn of(n: u8) -> Option<Self> {
        [Self::Lights, Self::Quench, Self::BreaksOff, Self::Cracks].into_iter().find(|e| *e as u8 == n)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Yield {
    /// Kilowatts of heat from the gas, and of electricity.
    pub fusion: f32,
    pub power: f32,
    /// Share of the pressure the field can hold.
    pub strain: f32,
    pub event: Option<Event>,
}

/// How well the gas burns at this heat, 1 at best.
fn burns(heat: f32) -> f32 {
    let x = heat / BEST;
    let part = 2.0 * x / (1.0 + x * x);
    part * part * part
}

/// Go towards a goal by at most `most`.
fn towards(now: f32, goal: f32, most: f32) -> f32 {
    now + (goal - now).clamp(-most, most)
}

impl Ring {
    pub fn new() -> Self {
        Self { cold: WARM, field: 0.0, gas: 0.0, heat: 0.0, fuel: 0.0, wear: 0.0 }
    }

    /// Burns without any help.
    pub fn lit(&self) -> bool {
        self.gas * self.gas * burns(self.heat) > 0.3
    }

    /// After an accident gas and heating are off until somebody asks again.
    pub fn step(&mut self, wish: &mut Wish, build: &Build, dt: f32) -> Yield {
        let mut out = Yield::default();
        // Long steps, as after a pause, are taken in short ones.
        let turns = (dt / 0.1) as u32 + 1;
        for _ in 0..turns.min(600) {
            let part = self.tick(wish, build, dt / turns as f32);
            out = Yield { event: part.event.or(out.event), ..part };
            if part.event.is_some_and(|e| e != Event::Lights) {
                (wish.gas, wish.heating) = (0.0, 0.0);
            }
        }
        out
    }

    fn tick(&mut self, wish: &Wish, build: &Build, dt: f32) -> Yield {
        let mut out = Yield::default();
        let was = self.lit();
        // Cold is harder to reach the colder it gets.
        let taken = build.cooling.clamp(0.0, 1.0) * 4.0 * (self.cold / WARM + 0.15);
        self.cold = (self.cold + ((WARM - self.cold) * 0.0015 - taken) * dt).clamp(COLDEST, WARM);

        if self.cold < CARRIES {
            self.field = towards(self.field, wish.field.clamp(0.0, 1.0) * (build.coils >= 1.0) as u8 as f32, dt / RAMP);
        } else if self.field > 0.0 {
            // The current turns into heat at once.
            if self.field > 0.15 {
                out.event = Some(Event::Quench);
            }
            self.cold = (self.cold + self.field * 90.0).min(WARM);
            self.field = 0.0;
        }

        // Without a closed ring there is air inside.
        let tight = build.vessel >= 1.0 && self.fuel > 0.0;
        let before = self.gas;
        self.gas = towards(self.gas, if tight { wish.gas.clamp(0.0, 1.0) } else { 0.0 }, dt / FLOWS);
        // What streams in is cold.
        self.heat *= (before / self.gas.max(0.001)).min(1.0);
        if self.gas < 0.02 {
            self.heat = 0.0;
            return out;
        }
        out.fusion = FULL * self.gas * self.gas * burns(self.heat);
        let heating = build.heaters * wish.heating.clamp(0.0, 1.0);
        let keeps = (KEEPS * self.field * self.field).max(0.15);
        let mass = MASS * self.gas;
        self.heat += ((heating + out.fusion * STAYS) / mass - self.heat / keeps) * dt;
        self.heat = self.heat.clamp(0.0, 600.0);
        self.fuel = (self.fuel - out.fusion / FULL * dt / LASTS).max(0.0);

        out.strain = self.gas * self.heat / BEST / (HOLDS * self.field * self.field).max(0.02);
        let carried = out.fusion.min(build.flow.clamp(0.0, 1.0) * FULL);
        // Heat nobody carries off eats the wall.
        self.wear += (out.fusion - carried) / FULL * dt / 40.0;
        out.power = carried.min(build.turbines) * TURNED;
        if !was && self.lit() {
            out.event = Some(Event::Lights);
        }
        if out.strain > 1.0 {
            // A little gas does little harm.
            let force = (self.gas * self.heat / BEST).min(1.5);
            if force > 0.05 {
                out.event = Some(Event::BreaksOff);
            }
            self.wear += force * 0.16;
            (self.gas, self.heat) = (0.0, 0.0);
            (out.fusion, out.power) = (0.0, 0.0);
        }
        if self.wear >= 1.0 {
            self.wear = 0.5;
            (self.gas, self.heat) = (0.0, 0.0);
            (out.fusion, out.power) = (0.0, 0.0);
            out.event = Some(Event::Cracks);
        }
        out
    }
}

/// The ring around the heart in blocks, once around.
pub const TUBE: [(i32, i32); 16] = [
    (3, 0), (3, 1), (2, 2), (1, 3), (0, 3), (-1, 3), (-2, 2), (-3, 1),
    (-3, 0), (-3, -1), (-2, -2), (-1, -3), (0, -3), (1, -3), (2, -2), (3, -1),
];
/// Coils stand on every second part of it.
pub const COILS: usize = TUBE.len() / 2;

/// The heart a part of the ring belongs to, and its place in the ring.
pub fn heart(is_heart: impl Fn([i32; 3]) -> bool, at: [i32; 3]) -> Option<([i32; 3], usize)> {
    TUBE.iter().enumerate().map(|(i, (x, z))| ([at[0] - x, at[1], at[2] - z], i)).find(|(c, _)| is_heart(*c))
}
