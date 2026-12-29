//! Houses and those who live in them. They take what they need from the depot
//! at the end of their road, pay for it and do the work. Nobody ever leaves.

use super::goods::Good::{self, *};
use super::kinds::Kind;
use super::research::Topic;
use super::time::Event;
use super::world::World;
use super::Refused;

/// Need and thousandths of a piece each person uses in half a minute.
pub const NEEDS: [(Good, u32); 5] = [(Water, 100), (Food, 100), (Briquette, 50), (Cloth, 25), (Tool, 25)];
const BEAT: u64 = 30_000;

pub fn needs(level: u8) -> &'static [(Good, u32)] {
    if level >= 2 { &NEEDS } else { &NEEDS[..2] }
}
pub fn beds(level: u8) -> u16 {
    if level >= 2 { 16 } else { 10 }
}
pub const UPGRADE: [(Good, u16); 2] = [(Steel, 4), (Brass, 4)];

impl World {
    pub(super) fn count_hands(&mut self) {
        for level in 0..2 {
            let jobs = self.jobs(level == 1).max(1);
            self.hands[level] = (self.people(level as u8 + 1) * 1000 / jobs).clamp(250, 1000) as u16;
        }
        for (i, (_, use_)) in NEEDS.iter().enumerate() {
            let living = self.all().filter(|(_, b)| b.kind == Kind::House && i < needs(b.level).len());
            // Each house asks for whole pieces.
            self.kept[i] = living.map(|(_, b)| (u32::from(b.people) * use_).div_ceil(1000).max(1) as i32).sum();
        }
    }

    pub(super) fn live(&mut self, n: u16) {
        let served = self.way_to_depot(n).is_some();
        let Some(b) = self.building(n).filter(|b| b.kind == Kind::House) else { return };
        let (level, people, mut hunger, mut content) = (b.level, b.people, b.hunger, b.content);
        let list = needs(level);
        for (i, (good, use_)) in list.iter().enumerate() {
            hunger[i] = (hunger[i] + u32::from(people) * use_).min(20_000);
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
        let pays = i64::from(grown) * i64::from(2 * all + 6 * happy) * i64::from(level) / i64::from(10 * all);
        if let Some(b) = self.building_mut(n) {
            (b.people, b.hunger, b.content) = (grown, hunger, content);
        }
        self.crowns += pays;
        self.earned += pays;
        if grown != people {
            self.count_hands();
            self.share_energy();
        }
        self.at(self.now + BEAT, Event::House(n));
    }

    pub fn can_upgrade(&self, n: u16) -> Result<(), Refused> {
        let b = self.building(n).filter(|b| b.kind == Kind::House && b.level == 1).ok_or(Refused::Busy)?;
        if !self.knows(Topic::Mechanics) {
            return Err(Refused::Unknown);
        }
        if b.people < beds(1) || b.content & 3 != 3 {
            return Err(Refused::Unhappy);
        }
        Ok(())
    }

    pub(super) fn upgrade(&mut self, n: u16) -> Result<(), Refused> {
        self.can_upgrade(n)?;
        self.pay(100, &UPGRADE)?;
        if let Some(b) = self.building_mut(n) {
            b.level = 2;
        }
        self.lay_out();
        Ok(())
    }
}
