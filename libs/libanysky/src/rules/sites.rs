//! The isles of the sky: what is special about each, what it takes to settle
//! there, and how one world holds several of them. The rules always work on
//! the isle in `World` itself; the others wait in `World::isles` until an
//! event of theirs is due.

use alloc::vec::Vec;
use core::mem::swap;

use super::cards::Deck;
use super::earth::Dig;
use super::energy::Net;
use super::goods::Good::{self, *};
use super::goods;
use super::island::{self, index, place, Field, Ground, Top, SIDE};
use super::kinds::Kind;
use super::links::Link;
use super::lotse::Rule;
use super::people::NEED;
use super::pleas::{Feast, Plea};
use super::rails::{Line, Train};
use super::relief;
use super::research::Topic;
use super::time::Event;
use super::trade::Order;
use super::weather;
use super::world::{Building, Note, World};
use super::Refused;
use crate::math::{hash, noise, sqrt};

pub const COUNT: usize = 9;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
#[repr(u8)]
pub enum Site {
    #[default]
    Home,
    Spring, Glass, Storm, Growth, Archive, Launch, Orbit,
    /// Found by the research ship.
    Wreck,
}

pub const ALL: [Site; COUNT] = [Site::Home, Site::Spring, Site::Glass, Site::Storm, Site::Growth, Site::Archive, Site::Launch, Site::Orbit, Site::Wreck];

pub struct Place {
    pub name: &'static str,
    pub text: &'static str,
    /// On the map, in hundreds of metres.
    pub at: [i32; 2],
    pub crowns: i64,
    pub goods: &'static [(Good, u16)],
    pub needs: Option<Topic>,
    /// How large it is, in fields from its middle.
    pub(super) size: f32,
}

const fn site(name: &'static str, text: &'static str, at: [i32; 2], crowns: i64, goods: &'static [(Good, u16)], needs: Topic, size: f32) -> Place {
    Place { name, text, at, crowns, goods, needs: Some(needs), size }
}

pub static PLACES: [Place; COUNT] = [
    Place { name: "Werkstatt", text: "Hier fing alles an.", at: [0, 0], crowns: 0, goods: &[], needs: None, size: 10.5 },
    site("Quellinsel", "Ein Bach stürzt über den Rand: Wasserräder, Pumpwerke und gutes Ackerland.", [30, -18], 2000, &[(Steel, 60), (Gear, 10), (Food, 30)], Topic::Airships, 13.0),
    site("Glasbank", "Staub aus reinem Quarz: Staubabscheider arbeiten dreimal so schnell.", [-34, -12], 2200, &[(Steel, 60), (Gear, 10), (Food, 30)], Topic::Airships, 10.0),
    site("Sturmkante", "Doppelter Wind und doppelter Schrott, aber heftige Stürme.", [20, 38], 2200, &[(Steel, 60), (Gear, 12), (Food, 30)], Topic::Airships, 9.5),
    site("Gewächsinsel", "Reste alter Biotechnik: Hier wachsen Kräuter, und Algen gedeihen doppelt.", [-30, 34], 5000, &[(Steel, 80), (Glass, 20), (Food, 40)], Topic::Healing, 11.5),
    site("Altes Rechenzentrum", "Abgeschaltete Teile von LOTSE. Wer sucht, findet Rechenkerne.", [-62, 8], 12000, &[(Steel, 80), (Tube, 16), (Tool, 20)], Topic::Lotse, 10.0),
    site("Startfeld", "Ein verlassener Raumhafen mit dem einzigen Boden, der Raketen trägt.", [58, 14], 20000, &[(Steel, 120), (Gear, 30), (Food, 40)], Topic::Rockets, 13.0),
    Place { name: "Orbitalstation", text: "Kein Wetter, keine Last, keine Luft. Nur Synths arbeiten hier mit voller Kraft, und die Wärme muss hinaus.", at: [58, -60], crowns: 0, goods: &[], needs: Some(Topic::Rockets), size: 9.0 },
    site("Wrackinsel", "Ein gestrandeter Riesenfrachter liegt quer über dem Fels. Sortierwerke arbeiten hier doppelt.", [-18, -46], 2600, &[(Steel, 60), (Gear, 12), (Food, 30)], Topic::Airships, 11.0),
];

impl Site {
    pub fn from(n: u8) -> Option<Site> {
        ALL.get(n as usize).copied()
    }
    pub fn place(self) -> &'static Place {
        &PLACES[self as usize]
    }
    /// Hundreds of metres between two of them.
    pub fn far(self, other: Site) -> u64 {
        let ([a, b], [c, d]) = (self.place().at, other.place().at);
        sqrt(((a - c) * (a - c) + (b - d) * (b - d)) as f32) as u64
    }
    /// How fast a machine works here, in thousandths.
    pub fn bonus(self, kind: Kind) -> i32 {
        match (self, kind) {
            (Site::Glass, Kind::DustTrap) => 3000,
            (Site::Storm, Kind::Catcher) | (Site::Growth, Kind::Tank) | (Site::Wreck, Kind::Sorter) => 2000,
            (Site::Spring, Kind::Acre) => 1500,
            _ => 1000,
        }
    }

    /// The flat ground this place had in old games.
    pub fn ground(self, seed: u32) -> Vec<Field> {
        if self == Site::Home {
            return island::home(seed);
        }
        let size = self.place().size;
        let seed = hash(seed ^ (self as u32) << 8);
        let mid = SIDE as f32 / 2.0;
        let mut fields: Vec<Field> = (0..(SIDE * SIDE) as usize)
            .map(|i| {
                let [x, y] = place(i);
                let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
                let far = sqrt(dx * dx * 0.95 + dy * dy * 1.05);
                let ground = if self == Site::Orbit {
                    // An octagon of plates.
                    if dx.abs().max(dy.abs()).max((dx.abs() + dy.abs()) * 0.72) < size { Ground::Deck } else { Ground::Sky }
                } else if far < size + 4.0 * noise(x as f32 * 0.24, y as f32 * 0.24, seed) {
                    Ground::Rock
                } else {
                    Ground::Sky
                };
                Field { ground, level: super::land::BASE, ..Field::default() }
            })
            .collect();
        let m = SIDE / 2;
        // A quay for the first ship, with open sky behind it.
        for y in m..m + 5 {
            for x in m + 5..m + 18 {
                let f = &mut fields[index(x, y)];
                f.ground = if x >= m + 11 { Ground::Sky } else if f.ground == Ground::Sky { Ground::Deck } else { f.ground };
                f.level = super::land::BASE;
            }
        }
        if self == Site::Spring {
            for y in 1..m - 3 {
                let bend = (noise(y as f32 * 0.3, 0.5, seed) * 5.0) as i32;
                for x in [m - 7 + bend, m - 6 + bend] {
                    let f = &mut fields[index(x, y)];
                    if f.ground == Ground::Rock {
                        f.ground = Ground::Water;
                    }
                }
            }
        }
        fields
    }
}

/// Everything that belongs to one isle.
pub struct Isle {
    pub maintenance: super::maintenance::Maintenance,
    pub springs: super::springs::Springs,
    pub waste: super::waste::Waste,
    pub council: super::council::Council,
    pub projects: super::projects::Projects,
    pub annals: super::annals::Annals,
    pub health: super::health::Health,
    pub security: super::security::Security,
    pub site: Site,
    pub fields: Vec<Field>,
    pub land: Vec<u8>,
    pub digs: Vec<Dig>,
    pub links: Vec<Link>,
    pub buildings: Vec<Option<Building>>,
    pub stock: [i32; goods::COUNT],
    pub orders: [Order; goods::COUNT],
    pub rules: Vec<Rule>,
    pub decks: [Deck; 2],
    pub trains: Vec<Option<Train>>,
    pub nets: Vec<Net>,
    pub lines: Vec<Line>,
    pub(super) parts: Vec<u16>,
    pub hands: [u16; 4],
    pub kept: [i32; NEED],
    pub storm: u8,
    /// Computing power it gives, and what its machines ask for.
    pub thinks: [i32; 2],
    pub plea: Option<Plea>,
    pub feast: Option<Feast>,
    pub(super) bundles: super::delivery::Bundles,
}

impl Default for Isle {
    fn default() -> Isle {
        Isle {
            maintenance: Default::default(), springs: Default::default(), waste: Default::default(), council: Default::default(), projects: Default::default(), annals: Default::default(), health: Default::default(), security: Default::default(), site: Default::default(),
            fields: Default::default(), land: Default::default(), digs: Default::default(), links: Default::default(),
            buildings: Default::default(), stock: [0; goods::COUNT], orders: [Order::default(); goods::COUNT], rules: Default::default(),
            decks: Default::default(), trains: Default::default(), nets: Default::default(), lines: Default::default(),
            parts: Default::default(), hands: Default::default(), kept: Default::default(), storm: Default::default(),
            thinks: Default::default(), plea: Default::default(), feast: Default::default(), bundles: Default::default(),
        }
    }
}

impl World {
    fn exchange_isle(&mut self, k: u8) {
        let Some(i) = self.isles.get_mut(k as usize) else { return };
        swap(&mut self.site, &mut i.site);
        swap(&mut self.fields, &mut i.fields);
        swap(&mut self.land, &mut i.land);
        swap(&mut self.digs, &mut i.digs);
        swap(&mut self.links, &mut i.links);
        swap(&mut self.buildings, &mut i.buildings);
        swap(&mut self.stock, &mut i.stock);
        swap(&mut self.orders, &mut i.orders);
        swap(&mut self.rules, &mut i.rules);
        swap(&mut self.maintenance, &mut i.maintenance);
        swap(&mut self.springs, &mut i.springs);
        swap(&mut self.waste, &mut i.waste);
        swap(&mut self.council, &mut i.council);
        swap(&mut self.projects, &mut i.projects);
        swap(&mut self.annals, &mut i.annals);
        swap(&mut self.health, &mut i.health);
        swap(&mut self.security, &mut i.security);
        swap(&mut self.decks, &mut i.decks);
        swap(&mut self.trains, &mut i.trains);
        swap(&mut self.nets, &mut i.nets);
        swap(&mut self.lines, &mut i.lines);
        swap(&mut self.parts, &mut i.parts);
        swap(&mut self.hands, &mut i.hands);
        swap(&mut self.kept, &mut i.kept);
        swap(&mut self.storm, &mut i.storm);
        swap(&mut self.thinks, &mut i.thinks);
        swap(&mut self.plea, &mut i.plea);
        swap(&mut self.feast, &mut i.feast);
        swap(&mut self.bundles, &mut i.bundles);
    }
    /// Turn to another isle. The place of the present one in the list is empty.
    pub(super) fn enter(&mut self, k: u8) {
        if k == self.here || k as usize >= self.isles.len() {
            return;
        }
        self.exchange_isle(self.here);
        self.here = k;
        self.exchange_isle(k);
    }
    /// The player looks at another isle.
    pub fn visit(&mut self, k: u8) {
        self.enter(k);
        self.changed = self.changed.wrapping_add(1);
    }
    /// Do something on every isle.
    pub(super) fn everywhere(&mut self, mut f: impl FnMut(&mut World)) {
        let here = self.here;
        for k in 0..self.isles.len() as u8 {
            self.enter(k);
            f(self);
        }
        self.enter(here);
    }

    pub fn site_of(&self, k: u8) -> Site {
        if k == self.here { self.site } else { self.isles.get(k as usize).map_or(Site::Home, |i| i.site) }
    }
    pub fn stock_of(&self, k: u8) -> &[i32; goods::COUNT] {
        self.isles.get(k as usize).filter(|_| k != self.here).map_or(&self.stock, |i| &i.stock)
    }
    pub fn buildings_of(&self, k: u8) -> impl Iterator<Item = &Building> {
        self.isles.get(k as usize).filter(|_| k != self.here).map_or(&self.buildings, |i| &i.buildings).iter().flatten()
    }
    /// The buildings of all isles.
    pub fn everyone(&self) -> impl Iterator<Item = &Building> {
        self.buildings.iter().chain(self.isles.iter().flat_map(|i| &i.buildings)).flatten()
    }
    pub fn isle_at(&self, site: Site) -> Option<u8> {
        (0..self.isles.len() as u8).find(|k| self.site_of(*k) == site)
    }
    /// People of this level on all isles together.
    pub fn settlers(&self, level: u8) -> u32 {
        self.everyone().filter(|b| b.kind == Kind::House && b.level >= level).map(|b| u32::from(b.people)).sum()
    }

    // The weather is another one on every isle.
    fn sky_seed(&self) -> u32 {
        if self.site == Site::Home { self.seed } else { hash(self.seed ^ 0x51E ^ self.site as u32) }
    }
    pub fn storm_at(&self, now: u64) -> u8 {
        match (self.site, weather::storm(self.sky_seed(), now)) {
            (Site::Orbit, _) | (_, 0) => 0,
            (Site::Storm, n) => (n + 1).min(3),
            (_, n) => n,
        }
    }
    /// Begin, end and strength of the next one, `None` where there are none.
    pub fn next_storm(&self) -> Option<(u64, u64, u8)> {
        let (begin, end, _) = weather::next_storm(self.sky_seed(), self.now);
        (self.site != Site::Orbit).then(|| (begin, end, self.storm_at(begin)))
    }
    pub fn wind(&self) -> i32 {
        weather::wind(self.sky_seed(), self.now) * match self.site { Site::Orbit => 0, Site::Storm => 2, _ => 1 }
    }
    pub fn sun(&self) -> i32 {
        if self.site == Site::Orbit { 2000 } else { weather::sun(self.now) }
    }

    /// Whether settlers could set out for this place now.
    pub fn can_found(&self, site: Site) -> Result<(), Refused> {
        let p = site.place();
        if !self.sighted(site) {
            return Err(Refused::Unseen);
        }
        if site == Site::Orbit || p.needs.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        if self.isle_at(site).is_some() || self.settling[site as usize].is_some() {
            return Err(Refused::Busy);
        }
        self.yard()
    }
    /// A shipyard on this isle that is at work.
    pub(super) fn yard(&self) -> Result<(), Refused> {
        self.all().any(|(_, b)| b.kind == Kind::Yard && b.on && b.rate > 0).then_some(()).ok_or(Refused::NoYard)
    }
    pub(super) fn found_isle(&mut self, site: Site) -> Result<(), Refused> {
        self.can_found(site)?;
        let p = site.place();
        self.pay(p.crowns, p.goods)?;
        let until = self.now + 60_000 + self.site.far(site) * 3000;
        self.settling[site as usize] = Some((self.now, until));
        self.at(until, Event::Settle(site as u8));
        Ok(())
    }

    /// A world in which settlers live there already, for pictures and tests.
    pub fn wild(site: Site, seed: u32) -> World {
        let mut w = World::new(seed);
        if site != Site::Home {
            w.settle(site);
            w.visit(1);
        }
        w
    }

    /// The settlers have landed.
    pub(super) fn settle(&mut self, site: Site) {
        self.settling[site as usize] = None;
        if self.isle_at(site).is_some() {
            return;
        }
        let here = self.here;
        let (fields, land) = if self.plain { (site.ground(self.seed), super::land::flat()) } else { relief::isle(site, self.seed) };
        self.isles.push(Isle { site, fields, land, hands: [250; 4], ..Isle::default() });
        self.enter(self.isles.len() as u8 - 1);
        for (good, n) in [(Steel, 60), (Water, 30), (Food, 30), (Briquette, 20), (Brass, 20), (Gear, 8)] {
            self.stock[good as usize] = n;
        }
        let m = SIDE / 2;
        self.found(Kind::Heart, m - 1, m - 1, 0);
        self.found(Kind::Depot, m - 1, m + 3, 0);
        let quay = if self.plain || site == Site::Orbit { relief::OLD_QUAY } else { relief::QUAY };
        self.found(Kind::Dock, m + quay - 3, m + 1, 0);
        for x in m - 5..m + quay - 3 {
            let f = &mut self.fields[index(x, m + 2)];
            if f.building == 0 && f.ground != Ground::Sky {
                f.top = Top::Road;
            }
        }
        self.at(self.now + 5000, Event::Weather);
        self.at(self.now + 60_000, Event::Minute);
        self.lay_out();
        self.lay_veins();
        self.enter(here);
        self.say(Note::Settled(site));
        if super::memory::MEMORIES.iter().any(|m| m.site == site) {
            self.say(Note::Stack(site));
        }
    }
}
