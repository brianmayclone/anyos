//! Now and then the people around a house ask for something. Whoever gives it
//! to them gets a feast, and everybody nearby is happier for a while. Whoever
//! does not loses nothing.

use super::goods::Good::{self, *};
use super::kinds::Kind;
use super::mood::{apart, NEAR};
use super::world::{Note, World};
use super::Refused;
use crate::math::hash;

/// How long they wait, and how long a feast lasts.
const PATIENCE: u64 = 600_000;
pub const FEAST: u64 = 600_000;
/// About one wish in so many minutes, on isles with so many people.
const RARE: u32 = 12;
const PEOPLE: u32 = 30;

pub struct Wish {
    pub good: Good,
    pub count: u16,
    pub what: &'static str,
}
const fn wish(good: Good, count: u16, what: &'static str) -> Wish {
    Wish { good, count, what }
}
/// Two for each level.
pub static WISHES: [Wish; 8] = [
    wish(Food, 20, "für ein Straßenfest"), wish(Steel, 10, "für ein Karussell"),
    wish(Cloth, 12, "für bunte Fahnen"), wish(Gear, 6, "für ein Uhrwerkrennen"),
    wish(Bread, 20, "für ein Fest"), wish(Radio, 4, "für einen Tanzabend"),
    wish(Glass, 10, "für hundert Laternen"), wish(Fuel, 6, "für ein Feuerwerk"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plea {
    pub house: u16,
    /// Number in `WISHES`.
    pub what: u8,
    pub until: u64,
}
impl Plea {
    pub fn wish(&self) -> &'static Wish {
        &WISHES[usize::from(self.what) % WISHES.len()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Feast {
    pub house: u16,
    pub until: u64,
}

impl World {
    fn lived_in(&self, n: u16) -> bool {
        self.building(n).is_some_and(|b| b.kind == Kind::House && b.people > 0)
    }

    /// Once a minute on every isle.
    pub(super) fn hope(&mut self) {
        self.plea = self.plea.filter(|p| p.until > self.now && self.lived_in(p.house));
        self.feast = self.feast.filter(|f| f.until > self.now && self.lived_in(f.house));
        let chance = hash(hash(self.seed ^ (self.site as u32) << 16) ^ (self.now / 60_000) as u32);
        if self.plea.is_some() || self.feast.is_some() || chance % RARE != 0 {
            return;
        }
        let houses: alloc::vec::Vec<(u16, u8)> = self.all().filter(|(n, _)| self.lived_in(*n)).map(|(n, b)| (n, b.level)).collect();
        if self.all().map(|(_, b)| u32::from(b.people)).sum::<u32>() < PEOPLE {
            return;
        }
        let pick = hash(chance);
        let (house, level) = houses[pick as usize % houses.len()];
        let what = (level.clamp(1, 4) - 1) * 2 + (hash(pick) & 1) as u8;
        self.plea = Some(Plea { house, what, until: self.now + PATIENCE });
        self.say(Note::Plea(self.site, what));
    }

    pub(super) fn grant(&mut self) -> Result<(), Refused> {
        let plea = self.plea.filter(|p| p.until > self.now && self.lived_in(p.house)).ok_or(Refused::Nothing)?;
        let w = plea.wish();
        self.pay(0, &[(w.good, w.count)])?;
        self.paper_granted(plea);
        self.plea = None;
        self.feast = Some(Feast { house: plea.house, until: self.now + FEAST });
        Ok(())
    }

    /// Whether they are celebrating in this house.
    pub fn feasts(&self, house: u16) -> bool {
        let Some(f) = self.feast.filter(|f| f.until > self.now) else { return false };
        let (Some(host), Some(b)) = (self.building(f.house), self.building(house)) else { return false };
        host.kind == Kind::House && apart(host, b) <= NEAR
    }
}
