//! How content the people of a house are, from 0 to 100. Up to 60 points come
//! from the goods they get, up to 40 from what is around the house: quiet, and
//! places to go to after work. Decorations, feasts and a bin that was emptied
//! give extra points. Waste in the streets costs some of them.
//! What they cannot have yet is not asked for.

use alloc::vec::Vec;

use super::goods::Good;
use super::kinds::Kind;
use super::people::{needs, LEVELS};
use super::world::{Building, World};

/// How far people go to a place, and how far loud machines are heard.
pub const NEAR: i32 = 8;
pub const HEARD: i32 = 3;
/// A house gets four points for each different decoration in sight.
pub const SIGHT: i32 = 8;
const DECORATIONS: [Kind; 5] = [Kind::BrassLamp, Kind::SteamFountain, Kind::ClockColumn, Kind::AviatorStatue, Kind::AutomatonStatue];
/// From here on a house may be lifted to the next level.
pub const LIFT: u8 = 70;
/// Below the first they work less, from the second on more.
pub const POOR: u8 = 40;
pub const FINE: u8 = 80;
/// Points of a feast.
const FEAST: u32 = 15;
/// Speed a place needs so that anybody goes there.
const OPEN: u16 = 200;

pub struct Comfort {
    pub name: &'static str,
    /// The place that gives it. Quiet comes from none.
    pub place: Option<Kind>,
}
pub static COMFORTS: [Comfort; 6] = [
    Comfort { name: "Ruhe", place: None },
    Comfort { name: "Geselligkeit", place: Some(Kind::Tavern) },
    Comfort { name: "Sauberkeit", place: Some(Kind::Bath) },
    Comfort { name: "Basteln", place: Some(Kind::Makerspace) },
    Comfort { name: "Unterhaltung", place: Some(Kind::Cinema) },
    Comfort { name: "Fernweh", place: Some(Kind::Observatory) },
];
/// What people of this level ask for, the first of `COMFORTS`.
pub fn comforts(level: u8) -> &'static [Comfort] {
    &COMFORTS[..[2, 4, 5, 6][usize::from(level.clamp(1, 4)) - 1]]
}

/// Something a house goes without.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lack {
    Good(Good),
    /// One of `COMFORTS`.
    Comfort(u8),
}

impl Lack {
    pub fn name(self) -> &'static str {
        match self {
            Lack::Good(good) => good.name(),
            Lack::Comfort(n) => COMFORTS[usize::from(n) % COMFORTS.len()].name,
        }
    }
}

impl Kind {
    pub fn loud(self) -> bool {
        matches!(self, Kind::Press | Kind::Sorter | Kind::Foundry | Kind::GearShop | Kind::Smith | Kind::Boiler | Kind::Turbine | Kind::Lifter | Kind::Station | Kind::Paver
            | Kind::TractorYard | Kind::Yard | Kind::HullShop | Kind::Pad | Kind::Salvage | Kind::Fusion | Kind::Makerspace | Kind::Reader | Kind::Digger | Kind::Miller | Kind::Dredger | Kind::Grabber | Kind::Crusher | Kind::BeamPump | Kind::WastePlant)
    }
    /// Whether people go there after work.
    pub fn leisure(self) -> bool {
        COMFORTS.iter().any(|c| c.place == Some(self))
    }
    pub fn decoration(self) -> bool {
        DECORATIONS.contains(&self)
    }
    /// How far away houses benefit from this place or decoration.
    pub fn reach(self) -> i32 {
        match self {
            Kind::AviatorStatue | Kind::AutomatonStatue => 12,
            Kind::BrassLamp | Kind::SteamFountain | Kind::ClockColumn => SIGHT,
            _ => NEAR,
        }
    }
}

/// Fields between two buildings, 0 if they touch.
pub fn apart(a: &Building, b: &Building) -> i32 {
    let gap = |a: i32, la: i32, b: i32, lb: i32| (b - a - la).max(a - b - lb).max(0);
    let ([aw, ah], [bw, bh]) = (a.size(), b.size());
    gap(a.x, aw, b.x, bw).max(gap(a.y, ah, b.y, bh))
}

/// How much one of them gets done, in thousandths.
pub fn zeal(mood: u8) -> u32 {
    if mood < POOR { 900 } else if mood < FINE { 1000 } else { 1100 }
}
/// What they pay more, in hundredths.
pub fn thanks(mood: u8) -> i64 {
    if mood < FINE { 0 } else { 5 + i64::from(mood - FINE) }
}

impl World {
    /// What this house goes without. Nobody misses anything in an empty one.
    pub fn lacks(&self, house: u16) -> Vec<Lack> {
        let Some(b) = self.building(house).filter(|b| b.kind == Kind::House && b.people > 0) else { return Vec::new() };
        let goods = needs(b.level).iter().enumerate().filter(|(i, _)| b.content & (1 << i) == 0).map(|(_, n)| Lack::Good(n.0));
        goods.chain((0..comforts(b.level).len() as u8).filter(|i| b.quarter & (1 << i) == 0).map(Lack::Comfort)).collect()
    }
    /// All houses of this isle that go without it.
    pub fn lacking(&self, lack: Lack) -> Vec<u16> {
        self.all().map(|(n, _)| n).filter(|n| self.lacks(*n).contains(&lack)).collect()
    }
    /// The first loud machine that is heard in this house.
    pub fn noise(&self, house: u16) -> Option<u16> {
        let h = self.building(house)?;
        self.all().find(|(_, b)| {
            let reach = self.design_of(b).map_or_else(|| if b.kind.loud() { HEARD } else { 0 }, |d| d.noise());
            b.on && reach > 0 && apart(h, b) <= reach && !self.hidden(h, b)
        }).map(|(n, _)| n)
    }
    /// Whether anybody can go there now.
    pub fn opened(&self, n: u16) -> bool {
        self.building(n).is_some_and(|b| b.on && b.rate >= OPEN && (b.kind.spec().recipe.is_none() || b.work.is_some()))
    }
    /// The nearest place of this kind for a house, those that are open first.
    pub fn place_for(&self, house: u16, kind: Kind) -> Option<u16> {
        let h = self.building(house)?;
        self.all().filter(|(_, b)| b.kind == kind).map(|(n, b)| (!self.opened(n), apart(h, b), n)).filter(|p| p.1 <= NEAR).min().map(|p| p.2)
    }
    /// The houses whose people come here or see this decoration.
    pub fn guests(&self, place: u16) -> impl Iterator<Item = &Building> {
        let p = self.building(place);
        let reach = p.map_or(0, |p| p.kind.reach());
        self.all().map(|(_, b)| b).filter(move |b| b.kind == Kind::House && p.is_some_and(|p| apart(p, b) <= reach))
    }

    /// A second lamp can reach more houses, but never counts twice for one house.
    pub fn decoration_bonus(&self, house: u16) -> u8 {
        let Some(h) = self.building(house).filter(|b| b.kind == Kind::House) else { return 0 };
        self.decoration_points(h, i32::MAX)
    }

    fn decoration_points(&self, h: &Building, limit: i32) -> u8 {
        let mut seen = [false; DECORATIONS.len()];
        for (_, b) in self.all().filter(|(_, b)| b.on) {
            if let Some(i) = DECORATIONS.iter().position(|&kind| kind == b.kind) {
                if !seen[i] && apart(h, b) <= b.kind.reach().min(limit) {
                    seen[i] = true;
                }
            }
        }
        4 * seen.into_iter().filter(|&there| there).count() as u8
    }

    /// Version 6 lights reached only four fields. Preserve the saved mood
    /// between visits to a house, adding only the newly visible kinds.
    pub(super) fn extend_sight(&mut self) {
        if !self.all().any(|(_, b)| b.kind.decoration()) {
            return;
        }
        for n in 0..self.buildings.len() as u16 {
            let Some(h) = self.building(n).filter(|b| b.kind == Kind::House) else { continue };
            let extra = self.decoration_bonus(n) - self.decoration_points(h, 4);
            if let Some(b) = self.building_mut(n) {
                b.mood = (b.mood + extra).min(100);
            }
        }
    }

    /// Which comforts this house has now, one bit for each.
    fn quarter_of(&self, house: u16) -> u8 {
        let level = self.building(house).map_or(1, |b| b.level);
        comforts(level).iter().enumerate().fold(0, |sum, (i, c)| {
            let there = match c.place {
                None => self.noise(house).is_none(),
                Some(Kind::Tavern) if self.child_count(house) > 0 && (self.near_child_place(house, Kind::Playground).is_some() || self.mobile_play(house).is_some()) => true,
                Some(kind) => self.place_for(house, kind).is_some_and(|n| self.opened(n)),
            };
            sum | u8::from(there) << i
        })
    }

    /// Ask the people of a house anew. Returns whether they work otherwise now.
    pub(super) fn ask(&mut self, house: u16) -> bool {
        let quarter = self.quarter_of(house);
        let feast = if self.feasts(house) { FEAST } else { 0 };
        let tidy = self.tidiness(house);
        let sick = if self.health.cases.contains_key(&house) { super::health::GLOOM } else { 0 };
        let decoration = u32::from(self.decoration_bonus(house) + self.building(house).map_or(0, |b| self.view(b)));
        let Some(b) = self.building_mut(house) else { return false };
        let (goods, places) = (needs(b.level).len() as u32, comforts(b.level).len() as u32);
        let got = (b.content & ((1 << goods) - 1)).count_ones();
        let mood = ((60 * got / goods + 40 * quarter.count_ones() / places + feast + decoration + u32::from(tidy.0)).min(100) as u8).saturating_sub(tidy.1 + sick);
        let other = b.people > 0 && zeal(mood) != zeal(b.mood);
        (b.quarter, b.mood) = (quarter, mood);
        other
    }

    /// Something was built, switched or taken away: that is noticed at once.
    pub(super) fn look_around(&mut self) {
        let houses: alloc::vec::Vec<u16> = self.all().filter(|(_, b)| b.kind == Kind::House).map(|(n, _)| n).collect();
        let mut other = false;
        for n in houses {
            other |= self.ask(n);
        }
        if other {
            self.count_hands();
            self.share_energy();
        }
    }

    /// People of each level on this isle and how content they are.
    pub fn moods(&self) -> [(u32, u32); LEVELS.len()] {
        let mut sums = [(0, 0); LEVELS.len()];
        for (_, b) in self.all().filter(|(_, b)| b.kind == Kind::House) {
            let s = &mut sums[usize::from(b.level.clamp(1, 4)) - 1];
            s.0 += u32::from(b.people);
            s.1 += u32::from(b.people) * u32::from(b.mood);
        }
        sums.map(|(people, points)| (people, points / people.max(1)))
    }
}
