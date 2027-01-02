//! Houses and those who live in them. They take what they need from the depot
//! at the end of their road, pay for it and do the work. Nobody ever leaves.

use super::goods::Good::{self, *};
use super::kinds::Kind;
use super::mood::{thanks, zeal, LIFT};
use super::research::Topic;
use super::time::Event;
use super::world::World;
use super::Refused;

/// Need and thousandths of a piece each person uses in half a minute.
pub const NEEDS: [(Good, u32); NEED] = [
    (Water, 100), (Food, 100), (Briquette, 50), (Cloth, 25), (Tool, 25), (Bread, 60), (Radio, 10), (Medicine, 12), (Suit, 8),
];
pub const NEED: usize = 9;
/// What people of each level are called.
pub const LEVELS: [&str; 4] = ["Schrauber", "Mechaniker", "Signaltechniker", "Orbitalisten"];
const BEAT: u64 = 30_000;

pub fn needs(level: u8) -> &'static [(Good, u32)] {
    &NEEDS[..[2, 5, 7, 9][usize::from(level.clamp(1, 4)) - 1]]
}
pub fn beds(level: u8) -> u16 {
    [10, 16, 22, 28][usize::from(level.clamp(1, 4)) - 1]
}
/// What it takes to lift a house from this level to the next one.
pub fn upgrade(level: u8) -> Option<(i64, [(Good, u16); 2], Topic)> {
    Some(match level {
        1 => (100, [(Steel, 4), (Brass, 4)], Topic::Mechanics),
        2 => (300, [(Glass, 4), (Tube, 2)], Topic::Signals),
        3 => (800, [(Core, 1), (Hull, 2)], Topic::Orbitals),
        _ => return None,
    })
}

/// Milliseconds the work on a house of this level takes.
pub fn rebuilding(level: u8) -> u64 {
    [60_000, 120_000, 180_000][usize::from(level.clamp(1, 3)) - 1]
}

impl World {
    pub(super) fn count_hands(&mut self) {
        // Synths know every trade.
        let synths = 10 * self.all().filter(|(_, b)| b.kind == Kind::SynthHall && b.on && b.rate > 500).count() as u32;
        // The omnibus saves everybody the way on foot.
        let ride = if self.all().any(|(_, b)| b.kind == Kind::BusYard && b.on && b.work.is_some()) { 1250 } else { 1000 };
        for level in 0..4 {
            let jobs = self.jobs(level as u8).max(1);
            self.hands[level] = ((self.effort(level as u8 + 1) * ride / 1000 + synths * 1000) / jobs).clamp(250, 1000) as u16;
        }
        for (i, (good, use_)) in NEEDS.iter().enumerate() {
            let living = self.all().filter(|(_, b)| b.kind == Kind::House && i < needs(b.level).len());
            // Each house asks for whole pieces.
            self.kept[i] = living.map(|(n, _)| self.uses(n, *good, *use_, self.season_index()).div_ceil(1000).max(1) as i32).sum();
        }
    }

    /// What the people of this level get done, in thousandths of one of them.
    fn effort(&self, level: u8) -> u32 {
        self.all().filter(|(_, b)| b.kind == Kind::House && b.level == level).map(|(_, b)| u32::from(b.people) * zeal(b.mood)).sum()
    }

    pub(super) fn live(&mut self, n: u16) {
        let served = self.way_to_depot(n).is_some();
        let Some(b) = self.building(n).filter(|b| b.kind == Kind::House) else { return };
        let (level, people, mut hunger, mut content) = (b.level, b.people, b.hunger, b.content);
        let list = needs(level);
        let season = self.season_index();
        for (i, (good, use_)) in list.iter().enumerate() {
            hunger[i] = (hunger[i] + self.uses(n, *good, *use_, season)).min(20_000);
            let pieces = (hunger[i] / 1000) as i32;
            let stock = &mut self.stock[*good as usize];
            let there = served && *stock >= pieces.max(1);
            if there {
                *stock -= pieces;
                hunger[i] -= pieces as u32 * 1000;
                content |= 1 << i;
            } else {
                hunger[i] = hunger[i].min(1000);
                content &= !(1 << i);
            }
        }
        let happy = (content & ((1 << list.len()) - 1)).count_ones() as u16;
        let all = list.len() as u16;
        let most = beds(level) * (3 * all + 7 * happy) / (10 * all);
        let grown = if served && people < most { (people + 2).min(most) } else { people };
        if let Some(b) = self.building_mut(n) {
            (b.people, b.hunger, b.content) = (grown, hunger, content);
        }
        self.discard(n);
        if people == 0 && grown > 0 { self.birth(n); }
        let other = self.ask(n);
        let mood = self.building(n).map_or(0, |b| b.mood);
        let pays = i64::from(grown) * i64::from(2 * all + 6 * happy) * i64::from(level) * (100 + thanks(mood)) / i64::from(1000 * all);
        self.crowns += pays;
        self.earned += pays;
        self.book(super::annals::Line::Taxes, pays);
        if grown != people || other {
            self.count_hands();
            self.share_energy();
        }
        self.at(self.now + BEAT, Event::House(n));
    }

    pub fn can_upgrade(&self, n: u16) -> Result<(), Refused> {
        let b = self.building(n).filter(|b| b.kind == Kind::House).ok_or(Refused::Busy)?;
        if b.raise.is_some() {
            return Err(Refused::Rebuilding);
        }
        let (_, _, topic) = upgrade(b.level).ok_or(Refused::Busy)?;
        if !self.knows(topic) {
            return Err(Refused::Unknown);
        }
        let all = (1 << needs(b.level).len()) - 1;
        if b.people < beds(b.level) || b.content & all != all {
            return Err(Refused::Unhappy);
        }
        if b.mood < LIFT {
            return Err(Refused::Gloomy);
        }
        Ok(())
    }

    /// Pay for a better house and begin to work on it. Until that is done the
    /// people live, work and pay as before.
    pub(super) fn upgrade(&mut self, n: u16) -> Result<(), Refused> {
        self.can_upgrade(n)?;
        let (crowns, goods, _) = self.building(n).and_then(|b| upgrade(b.level)).ok_or(Refused::Busy)?;
        self.pay(crowns, &goods)?;
        let now = self.now;
        let Some(b) = self.building_mut(n) else { return Err(Refused::Nothing) };
        let until = now + rebuilding(b.level);
        b.raise = Some((now, until));
        self.at(until, Event::Raised(n));
        Ok(())
    }

    /// The work on a house is done.
    pub(super) fn raised(&mut self, n: u16) {
        let Some(b) = self.building_mut(n).filter(|b| b.raise.is_some()) else { return };
        b.raise = None;
        b.level += 1;
        self.lay_out();
        self.look_around();
    }
}
