//! How content the people of a house are, from 0 to 100. Up to 60 points come
//! from the goods they get, up to 40 from what is around the house: quiet, and
//! places to go to after work. Decorations and feasts give extra points.
//! What they cannot have yet is not asked for.

use super::kinds::Kind;
use super::people::{needs, LEVELS};
use super::world::{Building, World};

/// How far people go to a place, and how far loud machines are heard.
pub const NEAR: i32 = 8;
pub const HEARD: i32 = 3;
/// A house gets four points for each different decoration in sight.
pub const SIGHT: i32 = 4;
const DECORATIONS: [Kind; 3] = [Kind::BrassLamp, Kind::SteamFountain, Kind::ClockColumn];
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

impl Kind {
    pub fn loud(self) -> bool {
        matches!(self, Kind::Press | Kind::Sorter | Kind::Foundry | Kind::GearShop | Kind::Smith | Kind::Boiler | Kind::Turbine | Kind::Lifter | Kind::Station | Kind::Paver
            | Kind::TractorYard | Kind::Yard | Kind::HullShop | Kind::Pad | Kind::Salvage | Kind::Fusion | Kind::Makerspace)
    }
    /// Whether people go there after work.
    pub fn leisure(self) -> bool {
        COMFORTS.iter().any(|c| c.place == Some(self))
    }
    pub fn decoration(self) -> bool {
        DECORATIONS.contains(&self)
    }
}

/// Fields between two buildings, 0 if they touch.
pub(super) fn apart(a: &Building, b: &Building) -> i32 {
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
    /// The first loud machine that is heard in this house.
    pub fn noise(&self, house: u16) -> Option<u16> {
        let h = self.building(house)?;
        self.all().find(|(_, b)| {
            let reach = self.design_of(b).map_or_else(|| if b.kind.loud() { HEARD } else { 0 }, |d| d.noise());
            b.on && reach > 0 && apart(h, b) <= reach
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
        let reach = if p.is_some_and(|p| p.kind.decoration()) { SIGHT } else { NEAR };
        self.all().map(|(_, b)| b).filter(move |b| b.kind == Kind::House && p.is_some_and(|p| apart(p, b) <= reach))
    }

    /// A second lamp can reach more houses, but never counts twice for one house.
    pub fn decoration_bonus(&self, house: u16) -> u8 {
        let Some(h) = self.building(house).filter(|b| b.kind == Kind::House) else { return 0 };
        let mut seen = [false; DECORATIONS.len()];
        for (_, b) in self.all().filter(|(_, b)| b.on) {
            if let Some(i) = DECORATIONS.iter().position(|&kind| kind == b.kind) {
                if !seen[i] && apart(h, b) <= SIGHT {
                    seen[i] = true;
                }
            }
        }
        4 * seen.into_iter().filter(|&there| there).count() as u8
    }

    /// Which comforts this house has now, one bit for each.
    fn quarter_of(&self, house: u16) -> u8 {
        let level = self.building(house).map_or(1, |b| b.level);
        comforts(level).iter().enumerate().fold(0, |sum, (i, c)| {
            let there = match c.place {
                None => self.noise(house).is_none(),
                Some(kind) => self.place_for(house, kind).is_some_and(|n| self.opened(n)),
            };
            sum | u8::from(there) << i
        })
    }

    /// Ask the people of a house anew. Returns whether they work otherwise now.
    pub(super) fn ask(&mut self, house: u16) -> bool {
        let quarter = self.quarter_of(house);
        let feast = if self.feasts(house) { FEAST } else { 0 };
        let decoration = u32::from(self.decoration_bonus(house));
        let Some(b) = self.building_mut(house) else { return false };
        let (goods, places) = (needs(b.level).len() as u32, comforts(b.level).len() as u32);
        let got = (b.content & ((1 << goods) - 1)).count_ones();
        let mood = (60 * got / goods + 40 * quarter.count_ones() / places + feast + decoration).min(100) as u8;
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
