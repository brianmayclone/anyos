//! The laboratory: a flask over a burner. Substances react by how much there
//! is of them and how hot it gets. The rules are those of a game: right in
//! what they show, but no recipe for a real bench.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block;
use crate::physics::Cell;
use crate::world::World;

#[path = "lab/concrete.rs"]
pub mod concrete;
#[path = "lab/uses.rs"]
pub mod uses;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Stuff {
    Water,
    Ore,
    Stone,
    Sand,
    Ash,
    Fat,
    GoldOre,
    Sulfur,
    Acid,
    Lye,
    Lime,
    Salt,
    Iron,
    Gold,
    Fertilizer,
    Soap,
    Glass,
    Clay,
    Cement,
    RedGlass,
    GreenGlass,
    AmberGlass,
    /// The skin of a spider, and what is in it.
    Skin,
    Chitin,
    Gel,
}
use Stuff::*;

impl Stuff {
    pub const ALL: [Stuff; 25] = [Water, Ore, Stone, Sand, Ash, Fat, GoldOre, Sulfur, Acid, Lye, Lime, Salt, Iron, Gold, Fertilizer, Soap, Glass, Clay, Cement, RedGlass, GreenGlass, AmberGlass, Skin, Chitin, Gel];

    pub fn from_u8(n: u8) -> Option<Stuff> {
        Self::ALL.get(n as usize).copied()
    }

    /// What a material is in the flask.
    pub fn of(id: block::Id) -> Option<Stuff> {
        Some(match id {
            block::IRON_ORE => Ore,
            block::STONE | block::COBBLESTONE | block::LIMESTONE => Stone,
            block::SAND => Sand,
            block::MEAT => Fat,
            block::GOLD_ORE => GoldOre,
            block::CLAY => Clay,
            block::GLASS => Glass,
            id if block::shed(id).is_some() => Skin,
            _ => return Self::ALL.into_iter().find(|s| matches!(*s, Ash | Sulfur | Acid | Lye | Lime | Salt | Iron | Gold | Fertilizer | Soap | Cement | RedGlass | GreenGlass | AmberGlass | Chitin | Gel) && s.item() == Some(id)),
        })
    }

    /// What comes back out of it. Water and fat only go down the drain.
    pub fn item(self) -> Option<block::Id> {
        Some(match self {
            Water | Fat => return None,
            Ore => block::IRON_ORE,
            Stone => block::COBBLESTONE,
            Sand => block::SAND,
            Ash => block::ASH,
            GoldOre => block::GOLD_ORE,
            Sulfur => block::SULFUR,
            Acid => block::ACID,
            Lye => block::LYE,
            Lime => block::LIME,
            Salt => block::SALT,
            Iron => block::IRON,
            Gold => block::GOLD,
            Fertilizer => block::FERTILIZER,
            Soap => block::SOAP,
            Glass => block::GLASS,
            Clay => block::CLAY,
            Cement => block::CEMENT,
            RedGlass => block::RED_GLASS,
            GreenGlass => block::GREEN_GLASS,
            AmberGlass => block::AMBER_GLASS,
            Skin => block::SHED,
            Chitin => block::CHITIN,
            Gel => block::GEL,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Water => "Water",
            Fat => "Fat",
            _ => block::name(self.item().unwrap_or(0)),
        }
    }

    /// How much of it a material brings. A large skin has more in it.
    fn portion(id: block::Id) -> f32 {
        1.0 + block::shed(id).unwrap_or(0) as f32
    }

    fn is_wet(self) -> bool {
        matches!(self, Water | Acid | Lye)
    }
}

pub struct Reaction {
    pub needs: &'static [(Stuff, f32)],
    pub gives: &'static [(Stuff, f32)],
    /// Degrees from which it runs.
    pub from: f32,
    /// Part of what is there that reacts within a second.
    rate: f32,
    /// How much one unit of it warms the flask.
    warms: f32,
    /// How strongly it bubbles.
    gas: f32,
}

const fn when(from: f32, needs: &'static [(Stuff, f32)], gives: &'static [(Stuff, f32)], [rate, warms, gas]: [f32; 3]) -> Reaction {
    Reaction { needs, gives, from, rate, warms, gas }
}

pub static REACTIONS: [Reaction; 18] = [
    // Neutral, and hot.
    when(0.0, &[(Acid, 1.0), (Lye, 1.0)], &[(Salt, 1.0), (Water, 1.0)], [0.9, 230.0, 0.1]),
    when(0.0, &[(Ash, 1.0), (Acid, 1.0)], &[(Fertilizer, 2.0)], [0.5, 25.0, 0.8]),
    when(0.0, &[(Lime, 1.0), (Water, 1.0)], &[(Lye, 1.0)], [0.5, 150.0, 0.3]),
    when(40.0, &[(Ash, 1.0), (Water, 1.0)], &[(Lye, 1.0)], [0.2, 4.0, 0.1]),
    when(65.0, &[(Sulfur, 1.0), (Water, 1.0)], &[(Acid, 1.0)], [0.15, 22.0, 0.4]),
    when(50.0, &[(Fat, 1.0), (Lye, 1.0)], &[(Soap, 2.0)], [0.15, 3.0, 0.1]),
    // Lye takes everything from a skin but its chitin, sour that swells up.
    when(40.0, &[(Skin, 1.0), (Lye, 1.0)], &[(Chitin, 1.0), (Water, 1.0)], [0.15, 3.0, 0.3]),
    when(35.0, &[(Chitin, 1.0), (Acid, 1.0)], &[(Gel, 2.0)], [0.15, 3.0, 0.2]),
    // Acid leaves nothing of common metal, but gold does not care.
    when(30.0, &[(GoldOre, 1.0), (Acid, 1.0)], &[(Gold, 1.0)], [0.15, 10.0, 0.9]),
    when(15.0, &[(Iron, 1.0), (Acid, 1.0)], &[], [0.2, 18.0, 1.0]),
    when(15.0, &[(Stone, 1.0), (Acid, 1.0)], &[(Water, 1.0)], [0.2, 10.0, 1.0]),
    // Dry, in the strong flame.
    when(320.0, &[(Ore, 1.0)], &[(Iron, 1.0), (Sulfur, 1.0)], [0.2, 0.0, 0.4]),
    when(560.0, &[(Stone, 1.0)], &[(Lime, 1.0)], [0.2, 0.0, 0.5]),
    when(640.0, &[(Sand, 3.0), (Ash, 1.0), (Lime, 1.0)], &[(Glass, 5.0)], [0.25, 0.0, 0.1]),
    when(620.0, &[(Lime, 1.0), (Clay, 1.0)], &[(Cement, 2.0)], [0.25, 0.0, 0.2]),
    // A little metal or sulphur colours a lot of molten glass.
    when(700.0, &[(Glass, 4.0), (Gold, 1.0)], &[(RedGlass, 4.0)], [0.25, 0.0, 0.1]),
    when(700.0, &[(Glass, 4.0), (Iron, 1.0)], &[(GreenGlass, 4.0)], [0.25, 0.0, 0.1]),
    when(700.0, &[(Glass, 4.0), (Sulfur, 1.0)], &[(AmberGlass, 4.0)], [0.25, 0.0, 0.2]),
];

pub const ROOM: f32 = 20.0;
pub const COOL: f32 = 20.0;
/// Degrees the burner reaches: off, a small flame and a strong one.
const FLAMES: [f32; 3] = [COOL, 88.0, 900.0];
/// Water that may turn into steam within a second before the flask spills.
const CALM: f32 = 1.3;

#[derive(Clone, Debug, PartialEq)]
pub struct Vessel {
    pub stuff: BTreeMap<Stuff, f32>,
    pub heat: f32,
    /// 0 is off, 2 the strong flame.
    pub burner: u8,
    /// How strongly it bubbles, 0 to 1.
    pub fizz: f32,
}

impl Default for Vessel {
    fn default() -> Self {
        Self { stuff: BTreeMap::new(), heat: COOL, burner: 0, fizz: 0.0 }
    }
}

/// What a hand does at the bench.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    Burner(u8),
    Water,
    /// A material from the supplies.
    Add(block::Id),
    /// Everything that is good for something goes into the supplies.
    Take,
    Pour,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// It boiled over. `burns` with acid or lye in it.
    Spills(Cell, bool),
    /// The bench is gone with this in the flask.
    Lost(Cell),
}

impl Vessel {
    pub fn amount(&self, s: Stuff) -> f32 {
        self.stuff.get(&s).copied().unwrap_or(0.0)
    }

    pub fn full(&self) -> f32 {
        self.stuff.values().sum()
    }

    pub fn wet(&self) -> f32 {
        self.stuff.iter().filter(|s| s.0.is_wet()).map(|s| s.1).sum()
    }

    /// 0 is sour, 7 neutral, 14 the opposite. `None` in a dry flask.
    pub fn ph(&self) -> Option<f32> {
        let wet = self.wet();
        (wet > 0.05).then(|| {
            let x = (self.amount(Acid) - self.amount(Lye)) / wet;
            7.0 - 6.5 * crate::math::sqrt(x.abs()) * if x < 0.0 { -1.0 } else { 1.0 }
        })
    }

    fn change(&mut self, s: Stuff, by: f32) {
        let n = self.stuff.entry(s).or_insert(0.0);
        *n += by;
        if *n < 0.004 {
            self.stuff.remove(&s);
        }
    }

    /// False if there is no room.
    pub fn add(&mut self, s: Stuff) -> bool {
        self.fill(s, 1.0)
    }

    fn fill(&mut self, s: Stuff, much: f32) -> bool {
        if self.full() + much > ROOM + 0.01 {
            return false;
        }
        let inertia = self.inertia();
        self.change(s, much);
        // Cold things cool it.
        self.heat = COOL + (self.heat - COOL) * inertia / self.inertia();
        true
    }

    /// What the flask holds that can be carried away, whole units only.
    pub fn take(&mut self) -> Vec<(block::Id, u16)> {
        let mut out = Vec::new();
        for s in Stuff::ALL {
            let whole = (self.amount(s) + 0.06) as u16;
            if let (Some(id), true) = (s.item(), whole > 0) {
                out.push((id, whole));
                self.change(s, -(whole as f32));
            }
        }
        out
    }

    fn inertia(&self) -> f32 {
        1.0 + self.stuff.iter().map(|(s, n)| n * if s.is_wet() { 1.0 } else { 0.3 }).sum::<f32>()
    }

    /// True if it boils over.
    pub fn step(&mut self, dt: f32) -> bool {
        let goal = FLAMES[self.burner.min(2) as usize];
        // A wet flask takes the heat as steam, a bit at a time.
        let goal = if self.wet() > 0.0 { goal.min(140.0) } else { goal };
        let pull = if self.burner == 0 { 0.05 } else { 0.14 };
        self.heat += (goal - self.heat) * (pull * 4.0 / (3.0 + self.inertia()) * dt).min(1.0);
        let mut bubbles = 0.0;
        let mut steam = 0.0;
        for r in &REACTIONS {
            if self.heat < r.from {
                continue;
            }
            let most = r.needs.iter().map(|(s, n)| self.amount(*s) / n).fold(f32::MAX, f32::min);
            if most <= 0.0 {
                continue;
            }
            // The last bit goes to the end.
            let part = (r.rate * (most + 0.25) * dt).min(most);
            r.needs.iter().for_each(|(s, n)| self.change(*s, -n * part));
            r.gives.iter().for_each(|(s, n)| self.change(*s, n * part));
            self.heat += r.warms * part / self.inertia();
            bubbles += r.gas * part / dt;
            if r.warms > 0.0 && self.heat > 100.0 {
                steam += (self.heat - 100.0).min(r.warms * part / self.inertia()) * self.inertia() / 55.0 / dt;
            }
        }
        if self.wet() > 0.0 && self.heat > 100.0 {
            // It cannot get hotter than boiling, the rest leaves as steam.
            let gone = (self.heat - 100.0) * self.inertia() / 55.0;
            self.heat = 100.0;
            self.change(Water, -gone.min(self.amount(Water)));
            if self.amount(Water) <= 0.0 {
                // Without water acid and lye go up as well.
                let left = gone * 0.3;
                self.change(Acid, -left.min(self.amount(Acid)));
                self.change(Lye, -left.min(self.amount(Lye)));
            }
            bubbles += gone / dt + 0.4;
        }
        self.fizz += (bubbles.min(1.0) - self.fizz) * (dt * 4.0).min(1.0);
        if steam < CALM {
            return false;
        }
        self.stuff.values_mut().for_each(|n| *n *= 0.55);
        self.heat = 92.0;
        self.fizz = 1.0;
        true
    }

    fn burns(&self) -> bool {
        self.amount(Acid) + self.amount(Lye) > 0.5
    }
}

/// All flasks of a world.
#[derive(Default)]
pub struct Labs {
    pub vessels: BTreeMap<Cell, Vessel>,
}

impl Labs {
    /// Whether it did something, and what comes into the supplies.
    pub fn work(&mut self, world: &World, at: Cell, deed: Deed) -> Option<Vec<(block::Id, u16)>> {
        let [x, y, z] = at;
        if world.get_block(x, y, z) != block::LAB {
            return None;
        }
        let v = self.vessels.entry(at).or_default();
        match deed {
            Deed::Burner(n) => v.burner = n.min(2),
            Deed::Water => return v.add(Water).then(Vec::new),
            Deed::Add(id) => return v.fill(Stuff::of(id)?, Stuff::portion(id)).then(Vec::new),
            Deed::Take => return Some(v.take()),
            Deed::Pour => (v.stuff, v.heat) = (BTreeMap::new(), v.heat.min(100.0)),
        }
        Some(Vec::new())
    }

    pub fn step(&mut self, world: &World, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        self.vessels.retain(|&at, v| {
            let [x, y, z] = at;
            // Beyond the loaded land time stands still.
            if !world.is_loaded(x, z) {
                return true;
            }
            if world.get_block(x, y, z) != block::LAB {
                if v.full() > 0.5 {
                    signs.push(Sign::Lost(at));
                }
                return false;
            }
            if v.step(dt) {
                signs.push(Sign::Spills(at, v.burns()));
            }
            // An empty, cold one needs no memory.
            v.burner > 0 || v.full() > 0.0 || v.heat > COOL + 1.0
        });
        signs
    }
}
