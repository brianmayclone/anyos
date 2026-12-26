//! The fire below a boiler, as the rules of a game: a chimney draws air
//! through it, water carries the heat to the turbines, and a boiler that
//! runs dry puts its own fire out. Rules only, nothing here knows blocks.

/// Degrees of what stands around it.
pub const COLD: f32 = 20.0;
const BOILS: f32 = 100.0;
/// Heat of a fire with all the air it can use, in kilowatts.
pub const FULL: f32 = 900.0;
/// What a turbine makes of it.
pub const TURNED: f32 = 0.38;
/// Heat in one piece of coal, in kilowatt seconds.
pub const PIECE: f32 = 36_000.0;
/// Pieces of coal that fit in.
pub const BUNKER: f32 = 64.0;
/// Warmth one degree needs.
const MASS: f32 = 160.0;
/// Heat steam carries off for every degree above boiling.
const COOLS: f32 = 6.0;
/// The same through the walls.
const LEAKS: f32 = 0.3;
/// Seconds a fire needs to follow the air.
const FOLLOWS: f32 = 12.0;
/// What burns without a chimney.
pub const SMOULDERS: f32 = 0.1;
/// The damper closes over the last degrees below this.
const DAMPED: f32 = 360.0;
/// Here a plug of lead melts, and what is left of the steam kills the fire.
pub const PLUG: f32 = 600.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Firebox {
    /// Pieces of coal.
    pub coal: f32,
    /// Share of the full fire.
    pub fire: f32,
    pub heat: f32,
}

/// What is built around it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Around {
    /// Share of the air a full fire needs.
    pub draught: f32,
    pub water: bool,
    /// Heat the turbines can take, in kilowatts.
    pub turbines: f32,
}

impl Default for Firebox {
    fn default() -> Self {
        Self { coal: 0.0, fire: 0.0, heat: COLD }
    }
}

impl Firebox {
    /// Set fire to the coal. False if there is none, or if it burns already.
    pub fn light(&mut self) -> bool {
        let lit = self.coal > 0.0 && self.fire <= 0.0;
        if lit {
            self.fire = 0.05;
        }
        lit
    }

    /// Go on. Returns electricity in kilowatts, and whether the plug has
    /// just melted.
    pub fn step(&mut self, a: &Around, dt: f32) -> (f32, bool) {
        if self.fire > 0.0 {
            // Without steam nothing moves the damper.
            let damper = if a.water { ((DAMPED - self.heat) / 80.0).clamp(0.1, 1.0) } else { 1.0 };
            let wish = if self.coal > 0.0 { a.draught.clamp(SMOULDERS, 1.0) * damper } else { 0.0 };
            self.fire += (wish - self.fire) * (dt / FOLLOWS).min(1.0);
            if self.fire < 0.004 {
                self.fire = 0.0;
            }
        }
        let made = self.fire * FULL;
        self.coal = (self.coal - made * dt / PIECE).max(0.0);
        let taken = if a.water { a.turbines.min((self.heat - BOILS).max(0.0) * COOLS) } else { 0.0 };
        self.heat = (self.heat + (made - taken - (self.heat - COLD) * LEAKS) * dt / MASS).max(COLD);
        let melts = self.heat >= PLUG;
        if melts {
            (self.fire, self.heat) = (0.0, PLUG * 0.6);
        }
        (taken * TURNED, melts)
    }
}
