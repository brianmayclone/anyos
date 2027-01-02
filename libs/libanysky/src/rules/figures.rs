//! What a building does at this moment, in numbers: how busy it is, what it
//! makes and uses a minute, and what it draws from its net or gives to it.

use super::carts::Trip;
use super::energy::{store, BOILER, ELECTRIC, FUSION};
use super::goods::Good;
use super::kinds::Kind;
use super::world::{Building, World};

/// Steam or current of one building.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Draft {
    pub power: bool,
    /// Kilowatts, below zero what it uses. Of machines that rest it is zero.
    pub kw: i32,
    /// How much of what it needs it gets, in thousandths.
    pub share: u16,
}

impl Kind {
    /// The most steam a boiler of this kind gives, in kilowatts.
    pub fn boils(self) -> Option<i32> {
        match self {
            Kind::Boiler => Some(BOILER),
            Kind::ElectricBoiler => Some(ELECTRIC),
            _ => None,
        }
    }
    /// Whether the player can stop it.
    pub fn switched(self) -> bool {
        self.spec().workers > 0 || self == Kind::SynthHall
    }
}

impl Building {
    /// Carts on their way.
    pub fn driving(&self) -> usize {
        self.carts.iter().filter(|c| c.trip != Trip::Idle).count()
    }
    /// Pieces a minute in tenths: made of the goods it gives, used of those it takes.
    pub fn a_minute(&self, good: Good) -> u32 {
        let Some(r) = &self.kind.spec().recipe else { return 0 };
        self.recipe_per_minute(r, good)
    }
    pub fn recipe_per_minute(&self, r: &super::kinds::Recipe, good: Good) -> u32 {
        let rate = self.work.filter(|_| self.on).map_or(0, |w| u64::from(w.rate));
        let n = r.takes.iter().chain(r.gives).find(|t| t.0 == good).map_or(0, |t| u64::from(t.1));
        ((n * 600_000 * rate + 500 * u64::from(r.ms)) / (1000 * u64::from(r.ms))) as u32
    }
}

impl World {
    /// Kilowatts this boiler gives at the moment. All burning boilers of a net
    /// carry the same part of the load, with what the pipes lose.
    pub fn boiler_load(&self, n: u16) -> i32 {
        let heat = self.building(n).map_or(0, |b| self.heat(b));
        self.net_of(n, false).map_or(0, |t| {
            // What comes out of the stores is part of the supply, what goes into them of the load.
            let made = t.supply + t.flow.min(0);
            if made > 0 { heat * (t.demand + t.flow).clamp(0, made) / made } else { 0 }
        })
    }

    /// How busy it is, in thousandths, if that can be told. Stores tell how
    /// full they are, houses how many live there, depots how many carts drive.
    pub fn busy(&self, n: u16) -> Option<u16> {
        let b = self.building(n)?;
        if matches!(b.kind, Kind::Heart | Kind::Station | Kind::Radiator) {
            return None;
        }
        if !b.on {
            return Some(0);
        }
        if let Some((most, _)) = store(b) {
            return Some((b.charge * 1000 / most.max(1)) as u16);
        }
        if let Some(most) = b.kind.boils() {
            return Some((self.boiler_load(n) * 1000 / most) as u16);
        }
        Some(match b.kind {
            Kind::House => (u32::from(b.people) * 1000 / u32::from(super::people::beds(b.level))) as u16,
            Kind::Depot => (b.driving() * 1000 / b.carts.len().max(1)) as u16,
            _ if self.running(b) => b.rate.min(1000),
            _ => 0,
        })
    }

    /// Steam and current it uses or gives now, steam first.
    pub fn drafts(&self, n: u16) -> [Option<Draft>; 2] {
        let Some(b) = self.building(n) else { return [None; 2] };
        let s = b.kind.spec();
        [false, true].map(|power| {
            let net = self.net_of(n, power);
            let need = self.demand(b, power);
            if need > 0 {
                let share = net.map_or(0, |t| t.share);
                // Turbines and electric boilers rest while nobody wants what they make.
                let rests = matches!(b.kind, Kind::Turbine | Kind::ElectricBoiler) && b.rate == 0;
                let kw = if b.on && !rests { need * i32::from(share) / 1000 } else { 0 };
                return Some(Draft { power, kw: -kw, share });
            }
            let kw = match b.kind {
                Kind::Boiler | Kind::ElectricBoiler if !power => self.boiler_load(n),
                // Their speed counts in parts of 60 kW.
                _ if power && b.kind.dynamo() => (i32::from(b.rate) * 60 + 500) / 1000,
                Kind::Fusion if power => if b.on && b.work.is_some() { FUSION * i32::from(self.hands[usize::from(s.crew)]) / 1000 } else { 0 },
                Kind::WastePlant if power => if b.on && b.work.is_some() { super::waste::PLANT * i32::from(self.hands[usize::from(s.crew)]) / 1000 * self.efficiency(n) / 100 } else { 0 },
                _ => return None,
            };
            Some(Draft { power, kw, share: 1000 })
        })
    }
}
