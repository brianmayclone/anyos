//! The player's own airships. Each one flies between two isles and carries what
//! its list says, there and back. They burn briquettes and no storm stops them.
//! The rocket ferry does the same between the launch site and the orbit.

use alloc::string::String;

use super::errands::Kit;
use super::goods::{self, Good};
use super::kinds::Kind;
use super::research::Topic;
use super::sites::Site;
use super::time::Event;
use super::world::{Note, World};
use super::Refused;

/// How long a ship lies at the quay.
pub const LOAD: u64 = 25_000;
/// How long the yard works on one.
pub const BUILD: u64 = 120_000;
pub const MOST: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Class {
    Courier, Freighter, Liner, Ferry,
    /// These two follow no list, see `errands`.
    Crane, Scout,
}
pub const CLASSES: [Class; 6] = [Class::Courier, Class::Freighter, Class::Liner, Class::Crane, Class::Scout, Class::Ferry];
/// How many colours and crests there are. Crest 0 is none.
pub const PAINTS: u8 = 8;
pub const CRESTS: u8 = 8;
/// Letters in the name of a ship.
pub const NAME: usize = 20;

pub struct Design {
    pub name: &'static str,
    pub text: &'static str,
    pub crowns: i64,
    pub goods: &'static [(Good, u16)],
    pub space: u16,
    /// Milliseconds for a hundred metres.
    pace: u64,
    pub fuel: (Good, i32),
}

static DESIGNS: [Design; 6] = [
    Design { name: "Kurier", text: "Klein und schnell", crowns: 600, goods: &[(Good::Cloth, 12), (Good::Gear, 6), (Good::Brass, 10)], space: 40, pace: 700, fuel: (Good::Briquette, 2) },
    Design { name: "Frachter", text: "Das Rückgrat zwischen den Inseln", crowns: 1800, goods: &[(Good::Cloth, 40), (Good::Gear, 16), (Good::Steel, 40)], space: 200, pace: 1500, fuel: (Good::Briquette, 6) },
    Design { name: "Passagierschiff", text: "Reisende zahlen je Bewohner und Strecke", crowns: 2400, goods: &[(Good::Cloth, 40), (Good::Gear, 12), (Good::Glass, 16)], space: 20, pace: 1000, fuel: (Good::Briquette, 4) },
    Design { name: "Raketenfähre", text: "Startfeld und Orbit", crowns: 8000, goods: &[(Good::Hull, 16), (Good::Core, 2), (Good::Gear, 10)], space: 60, pace: 800, fuel: (Good::Fuel, 12) },
    Design { name: "Kranschiff", text: "Trägt ganze Gebäude auf eine andere Insel", crowns: 3000, goods: &[(Good::Cloth, 60), (Good::Gear, 24), (Good::Steel, 60)], space: 0, pace: 1700, fuel: (Good::Briquette, 8) },
    Design { name: "Forschungsschiff", text: "Misst Stürme, findet Wracks und Inseln", crowns: 1600, goods: &[(Good::Cloth, 24), (Good::Gear, 8), (Good::Tube, 6)], space: 0, pace: 700, fuel: (Good::Briquette, 3) },
];

impl Class {
    pub fn from(n: u8) -> Option<Class> {
        [Class::Courier, Class::Freighter, Class::Liner, Class::Ferry, Class::Crane, Class::Scout].get(n as usize).copied()
    }
    /// Whether it flies to and fro with goods.
    pub fn carries(self) -> bool {
        !matches!(self, Class::Crane | Class::Scout)
    }
    pub fn design(self) -> &'static Design {
        &DESIGNS[self as usize]
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ship {
    pub class: Class,
    /// The two isles.
    pub ends: [u8; 2],
    /// Which of them it lies at or flies to.
    pub at: u8,
    pub stands: bool,
    /// Still on the slip.
    pub new: bool,
    pub since: u64,
    pub until: u64,
    pub load: [u16; goods::COUNT],
    /// What it carries: 1 from the first isle to the second, 2 back, 0 nothing.
    pub cargo: [u8; goods::COUNT],
    /// Kettle, hull and propellers were improved so often.
    pub level: u8,
    pub trips: u32,
    pub paint: u8,
    pub crest: u8,
    /// Empty until the player gives it one.
    pub name: String,
    /// The building below a crane ship.
    pub kit: Option<Kit>,
}

impl Ship {
    pub fn space(&self) -> u16 {
        self.class.design().space * (4 + u16::from(self.level)) / 4
    }
    /// The isle it lies at or flies to.
    pub fn berth(&self) -> u8 {
        self.ends[usize::from(self.at)]
    }
    pub fn count(&self) -> u16 {
        self.load.iter().sum()
    }
    /// How far it has come, 0 to 1.
    pub fn way(&self, now: u64) -> f32 {
        (now.saturating_sub(self.since) as f32 / self.until.saturating_sub(self.since).max(1) as f32).min(1.0)
    }
    /// The price of the next improvement.
    pub fn better(&self) -> Option<(i64, [(Good, u16); 2])> {
        let k = u16::from(self.level) + 1;
        (k <= 3).then(|| (500 * i64::from(k), [(Good::Brass, 16 * k), (Good::Gear, 8 * k)]))
    }
}

/// Nothing in a name but letters that can be shown, and not too many.
pub fn clean_name(text: &str) -> String {
    let some: String = text.chars().filter(|c| !c.is_control()).take(NAME).collect();
    String::from(some.trim())
}

impl World {
    pub fn christen(&mut self, n: u16, name: &str) {
        if let Some(s) = self.ships.get_mut(n as usize).and_then(Option::as_mut) {
            s.name = clean_name(name);
        }
    }
    pub fn ship(&self, n: u16) -> Option<&Ship> {
        self.ships.get(n as usize)?.as_ref()
    }
    /// Whether a ship of this kind can be built here for a line to that isle.
    pub fn can_order_ship(&self, class: Class, to: u8) -> Result<(), Refused> {
        if to == self.here || to as usize >= self.isles.len() {
            return Err(Refused::NoIsle);
        }
        if self.ships.iter().flatten().count() >= MOST {
            return Err(Refused::Busy);
        }
        let ends = [self.site, self.site_of(to)];
        if class == Class::Ferry {
            if !ends.contains(&Site::Launch) || !ends.contains(&Site::Orbit) {
                return Err(Refused::NoPad);
            }
            let pad = |b: &super::world::Building| b.kind == Kind::Pad && b.on;
            return self.everyone().any(pad).then_some(()).ok_or(Refused::NoPad);
        }
        if ends.contains(&Site::Orbit) {
            return Err(Refused::NoAir);
        }
        if !self.knows(Topic::Airships) {
            return Err(Refused::Unknown);
        }
        if class == Class::Scout && !self.knows(Topic::Tubes) {
            return Err(Refused::Unknown);
        }
        self.yard()?;
        self.buildings_of(to).any(|b| b.kind == Kind::Dock).then_some(()).ok_or(Refused::NoDock)
    }

    pub(super) fn order_ship(&mut self, class: Class, to: u8) -> Result<(), Refused> {
        self.can_order_ship(class, to)?;
        self.pay(class.design().crowns, class.design().goods)?;
        let until = self.now + BUILD;
        let ship = Ship { class, ends: [self.here, to], at: 0, stands: true, new: true, since: self.now, until, load: [0; goods::COUNT], cargo: [0; goods::COUNT], level: 0, trips: 0, paint: class as u8 % 4, crest: 0, name: String::new(), kit: None };
        let n = self.ships.iter().position(Option::is_none).unwrap_or(self.ships.len());
        if n == self.ships.len() {
            self.ships.push(None);
        }
        self.ships[n] = Some(ship);
        self.at(until, Event::Ship(n as u16));
        Ok(())
    }

    pub(super) fn improve_ship(&mut self, n: u16) -> Result<(), Refused> {
        let (crowns, goods) = self.ship(n).ok_or(Refused::Nothing)?.better().ok_or(Refused::Busy)?;
        self.pay(crowns, &goods)?;
        if let Some(s) = self.ships[n as usize].as_mut() {
            s.level += 1;
        }
        Ok(())
    }

    pub(super) fn sell_ship(&mut self, n: u16) -> Result<(), Refused> {
        let mut ship = self.ships.get_mut(n as usize).and_then(Option::take).ok_or(Refused::Nothing)?;
        self.observatory.forget_crane(n);
        let d = ship.class.design();
        self.crowns += d.crowns;
        d.goods.iter().for_each(|(g, n)| self.stock[*g as usize] += i32::from(*n));
        while ship.level > 0 {
            ship.level -= 1;
            if let Some((crowns, goods)) = ship.better() {
                self.crowns += crowns;
                goods.iter().for_each(|(g, n)| self.stock[*g as usize] += i32::from(*n));
            }
        }
        if let Some((crowns, goods)) = ship.kit.map(|kit| kit.value(self)) {
            self.crowns += crowns;
            goods.iter().for_each(|(g, n)| self.stock[*g as usize] += i32::from(*n));
        }
        self.stock.iter_mut().zip(ship.load).for_each(|(s, n)| *s += i32::from(n));
        self.calendar.heap.retain(|e| e.0 .3 != Event::Ship(n));
        Ok(())
    }

    pub(super) fn ship_event(&mut self, n: u16) {
        let Some(mut s) = self.ship(n).cloned() else { return };
        self.enter(s.berth());
        if s.new {
            s.new = false;
            self.say(Note::Launched(s.class));
        }
        if !s.stands {
            s.stands = true;
            s.trips = s.trips.wrapping_add(1);
            if s.class == Class::Liner {
                // Whoever lives there likes to travel.
                let far = self.site_of(s.ends[0]).far(self.site_of(s.ends[1])) as i64;
                let people: u32 = self.all().filter(|(_, b)| b.kind == Kind::House).map(|(_, b)| u32::from(b.people)).sum();
                let fares = i64::from(people.min(80)) * far * (4 + i64::from(s.level)) / 160;
                self.crowns += fares;
                self.earned += fares;
            }
            if s.class == Class::Scout {
                self.sound(n);
            }
            self.unload_ship(&mut s);
            (s.since, s.until) = (self.now, self.now + LOAD);
        } else if s.class != Class::Crane {
            self.unload_ship(&mut s);
            self.load_ship(&mut s);
            self.sail(&mut s);
        }
        // A crane ship waits for an order.
        if s.class != Class::Crane || !s.stands {
            self.at(s.until, Event::Ship(n));
        }
        self.ships[n as usize] = Some(s);
    }

    /// Leave this isle for the other one.
    pub(super) fn sail(&mut self, s: &mut Ship) {
        let far = self.site_of(s.ends[0]).far(self.site_of(s.ends[1]));
        let (good, mut need) = s.class.design().fuel;
        if s.class == Class::Ferry && self.site == Site::Orbit {
            // Down it glides. A ferry that ran dry up there would be lost.
            need = 0;
        }
        // Without fuel the crew sails with the wind.
        let slow = if self.stock[good as usize] >= need { 1 } else { 4 };
        // Fuel is dear: no flight with nothing on board, and none back with
        // what found no room up there.
        let idle = if self.site == Site::Orbit { s.count() * 10 >= s.space() * 9 && s.cargo.iter().zip(s.load).all(|(way, n)| n == 0 || *way != s.at + 1) } else { s.count() == 0 && !s.cargo.contains(&(2 - s.at)) };
        if s.class == Class::Ferry && (slow > 1 || idle) {
            // A rocket does not sail.
            (s.since, s.until) = (self.now, self.now + 5000);
        } else {
            if slow == 1 {
                self.stock[good as usize] -= need;
            }
            // The wind blows from the first isle to the second.
            let wind = (self.wind().min(60) as u64) * 3;
            let wind = if s.class == Class::Ferry { 1000 } else if s.at == 0 { 1090 - wind } else { 910 + wind };
            s.stands = false;
            s.at = 1 - s.at;
            s.since = self.now;
            s.until = self.now + 6000 + far * s.class.design().pace * slow * wind / 1000 * 5 / (5 + u64::from(s.level));
        }
    }

    fn unload_ship(&mut self, s: &mut Ship) {
        let room = self.room();
        for g in 0..goods::COUNT {
            // Its own cargo for the other isle stays on board.
            if s.cargo[g] == s.at + 1 {
                continue;
            }
            let put = i32::from(s.load[g]).min(room - self.stock[g]).max(0);
            self.stock[g] += put;
            s.load[g] -= put as u16;
        }
    }
    /// A little of everything in turn. Something always stays on the isle.
    fn load_ship(&mut self, s: &mut Ship) {
        let kept: [i32; goods::COUNT] = core::array::from_fn(|g| super::people::NEEDS.iter().position(|k| k.0 as usize == g).map_or(0, |k| 2 * self.kept[k]).max(10));
        let list: alloc::vec::Vec<usize> = (0..goods::COUNT).filter(|g| s.cargo[*g] == s.at + 1).collect();
        // One good must not take the place of all the others.
        let most = s.space() / list.len().max(1) as u16;
        loop {
            let before = s.count();
            for &g in &list {
                let take = i32::from((s.space() - s.count()).min(4).min(most.max(1).saturating_sub(s.load[g]))).min(self.stock[g] - kept[g]).max(0);
                self.stock[g] -= take;
                s.load[g] += take as u16;
            }
            if s.count() == before {
                return;
            }
        }
    }
}
