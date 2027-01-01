//! What leaves the launch tower: satellites, the station, flights to the
//! asteroids and in the end the ship that goes far away.

use super::goods::Good::{self, *};
use super::island::{index, Top, SIDE};
use super::kinds::Kind;
use super::sites::{Isle, Site};
use super::time::Event;
use super::world::{Note, World};
use super::Refused;

pub const COUNT: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Mission {
    Satellite, Station, Asteroid, Farship,
}
pub const ALL: [Mission; COUNT] = [Mission::Satellite, Mission::Station, Mission::Asteroid, Mission::Farship];

pub struct Plan {
    pub name: &'static str,
    pub text: &'static str,
    pub goods: &'static [(Good, u16)],
    pub seconds: u32,
    /// Orbitalists that must live somewhere.
    pub crew: u32,
    pub from: Site,
}

static PLANS: [Plan; COUNT] = [
    Plan { name: "Satellit", text: "Drohnen fliegen 5 Felder weiter, Stürme sind 10 Minuten vorher zu sehen.", goods: &[(Hull, 6), (Fuel, 20), (Tube, 10)], seconds: 120, crew: 0, from: Site::Launch },
    Plan { name: "Orbitalstation", text: "Eine neue Baufläche über dem Wetter, für Synths und Kristallöfen.", goods: &[(Hull, 40), (Fuel, 60), (Core, 6), (Suit, 10)], seconds: 300, crew: 20, from: Site::Launch },
    Plan { name: "Asteroidenflug", text: "Bringt 24 Iridium. Dauert 20 Minuten, auch ohne dich.", goods: &[(Hull, 4), (Fuel, 40), (Suit, 2)], seconds: 1200, crew: 20, from: Site::Launch },
    Plan { name: "Fernschiff", text: "Startet im Orbit, dorthin, wo LOTSE zuletzt gehört wurde.", goods: &[(Hull, 80), (Fuel, 120), (Crystal, 30), (Core, 30), (Suit, 20), (Medicine, 20)], seconds: 600, crew: 40, from: Site::Orbit },
];

impl Mission {
    pub fn plan(self) -> &'static Plan {
        &PLANS[self as usize]
    }
}

impl World {
    pub fn flew(&self, m: Mission) -> bool {
        self.flown[m as usize] > 0
    }
    pub fn can_launch(&self, m: Mission) -> Result<(), Refused> {
        let p = m.plan();
        if self.site != p.from {
            return Err(if p.from == Site::Orbit { Refused::NotOrbit } else { Refused::NoPad });
        }
        if p.from == Site::Launch && !self.all().any(|(_, b)| b.kind == Kind::Pad && b.on && b.rate > 0) {
            return Err(Refused::NoPad);
        }
        if self.flights[m as usize].is_some() || (self.flew(m) && m != Mission::Asteroid) {
            return Err(Refused::Busy);
        }
        if self.settlers(4) < p.crew {
            return Err(Refused::NoCrew);
        }
        Ok(())
    }
    pub(super) fn launch(&mut self, m: Mission) -> Result<(), Refused> {
        self.can_launch(m)?;
        self.pay(0, m.plan().goods)?;
        let seconds = if m == Mission::Asteroid && self.observatory.course {
            self.observatory.course = false;
            1080
        } else {
            m.plan().seconds
        };
        let until = self.now + u64::from(seconds) * 1000;
        self.flights[m as usize] = Some((self.now, until));
        self.at(until, Event::Flight(m as u8));
        Ok(())
    }

    /// A flight has reached its goal.
    pub(super) fn landed(&mut self, m: Mission) {
        if self.flights[m as usize].take().is_none() {
            return;
        }
        self.flown[m as usize] = self.flown[m as usize].saturating_add(1);
        match m {
            Mission::Satellite => self.everywhere(World::lay_out),
            Mission::Station => self.open_station(),
            // The event belongs to the isle it left from, so its depot gets it.
            Mission::Asteroid => {
                self.stock[Iridium as usize] += 24;
                self.made[Iridium as usize] += 24;
            }
            Mission::Farship => self.ending = self.lotse.trust(),
        }
        self.say(Note::Flown(m));
    }

    fn open_station(&mut self) {
        if self.isle_at(Site::Orbit).is_some() {
            return;
        }
        let here = self.here;
        self.isles.push(Isle { site: Site::Orbit, fields: Site::Orbit.ground(self.seed), land: super::land::flat(), hands: [250; 4], ..Isle::default() });
        self.enter(self.isles.len() as u8 - 1);
        for (good, n) in [(Steel, 80), (Brass, 60), (Gear, 20), (Core, 4), (Glass, 20)] {
            self.stock[good as usize] = n;
        }
        let m = SIDE / 2;
        self.found(Kind::Heart, m - 1, m - 1, 0);
        self.found(Kind::Depot, m - 1, m + 3, 0);
        for x in m - 5..m + 6 {
            let f = &mut self.fields[index(x, m + 2)];
            if f.building == 0 {
                f.top = Top::Road;
            }
        }
        self.at(self.now + 5000, Event::Weather);
        self.at(self.now + 60_000, Event::Minute);
        self.lay_out();
        self.enter(here);
    }
}
