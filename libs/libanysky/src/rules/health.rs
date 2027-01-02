//! Who falls sick and who looks after them. People without water or food, or
//! without warmth in winter, grow weak. A doctor walks to houses nearby, an
//! ambulance brings others along the road to a free bed. Everybody gets well
//! again after a while, with or without help, and nobody leaves for good.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::annals::Line;
use super::goods::Good::{self, *};
use super::island::place;
use super::kinds::Kind;
use super::mood::{apart, NEAR};
use super::people::needs;
use super::projects::Project;
use super::rides::{Ride, LOOK};
use super::time::Event;
use super::waste::{Ways, STOP};
use super::world::World;
use super::Refused;

/// Strain is counted in half points: this much in a minute, and from when on people are sick.
pub const MORE: u8 = 2;
pub const SICK: u8 = 6;
/// How long it takes to get well without help, and how long nobody falls sick after that.
pub const NATURE: u64 = 360_000;
pub const SAFE: u64 = 180_000;
/// A treatment from when it begins, and the one of a hospital with medicine.
pub const TREAT: u64 = 120_000;
pub const QUICK: u64 = 60_000;
/// Points of mood a sick house loses.
pub const GLOOM: u8 = 5;
/// Milliseconds on foot for one field.
pub const WALK: u64 = 500;
/// Medicine that hospitals leave for the houses, if nobody says otherwise, and the most of it.
pub const RESERVE: u16 = 10;
pub const RESERVES: u16 = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Care {
    Waits,
    /// Somebody from there walks to the house and arrives at this time.
    Comes { place: u16, until: u64 },
    /// The ambulance of this station brings them to a bed that is kept there.
    Rides { station: u16, place: u16 },
    Treated { place: u16, until: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Case {
    pub since: u64,
    pub care: Care,
}

impl Case {
    /// When they are well again without any help.
    pub fn nature(&self) -> u64 {
        self.since + NATURE
    }
    /// The place where one bed is theirs.
    pub fn place(&self) -> Option<u16> {
        match self.care {
            Care::Waits => None,
            Care::Comes { place, .. } | Care::Rides { place, .. } | Care::Treated { place, .. } => Some(place),
        }
    }
    /// When something happens to them next.
    pub fn next(&self) -> u64 {
        match self.care {
            Care::Waits | Care::Rides { .. } => self.nature(),
            Care::Comes { until, .. } | Care::Treated { until, .. } => until,
        }
    }
}

/// Where an ambulance drives: to the sick, with them to a bed, or home.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Errand {
    Fetch(u16),
    Bring(u16),
    Home,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ambulance {
    pub errand: Errand,
    pub ride: Ride,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Health {
    /// House: half points of strain, never 0.
    pub strain: BTreeMap<u16, u8>,
    pub cases: BTreeMap<u16, Case>,
    /// House: until when nobody falls sick there again.
    pub safe: BTreeMap<u16, u64>,
    /// Station: where its car is, if it is not at home.
    pub cars: BTreeMap<u16, Ambulance>,
    pub reserve: u16,
}

impl Default for Health {
    fn default() -> Self {
        Health { strain: BTreeMap::new(), cases: BTreeMap::new(), safe: BTreeMap::new(), cars: BTreeMap::new(), reserve: RESERVE }
    }
}

impl World {
    /// Beds of a practice, a hospital, or of a doctor on the road at a depot.
    pub fn beds_of(&self, n: u16) -> usize {
        match self.building(n).map(|b| b.kind) {
            Some(Kind::Practice) => 2,
            Some(Kind::Hospital) => 6,
            Some(Kind::Depot) if self.projects.active.contains(&Some(Project::Surgery(n))) => 2,
            _ => 0,
        }
    }
    /// Beds somebody lies in, and those kept for somebody on the way.
    pub fn beds_taken(&self, n: u16) -> (usize, usize) {
        let mine = || self.health.cases.values().filter(|c| c.place() == Some(n));
        let all = mine().count();
        let used = mine().filter(|c| matches!(c.care, Care::Treated { .. })).count();
        (used, all - used)
    }
    fn free_bed(&self, n: u16) -> bool {
        let (used, kept) = self.beds_taken(n);
        self.building(n).is_some_and(|b| b.on) && used + kept < self.beds_of(n)
    }
    /// All places with beds on this isle.
    pub fn surgeries(&self) -> Vec<u16> {
        self.all().map(|(n, _)| n).filter(|n| self.beds_of(*n) > 0).collect()
    }

    /// What makes the people of this house weak now.
    pub fn ails(&self, house: u16) -> Option<Good> {
        let b = self.building(house).filter(|b| b.kind == Kind::House && b.people > 0)?;
        let winter = self.season_index() % 4 == 3;
        needs(b.level).iter().enumerate().filter(|(i, _)| b.content & (1 << i) == 0).map(|(_, t)| t.0).find(|g| matches!(g, Water | Food) || *g == Briquette && winter)
    }
    /// Whether anybody falls sick on this isle at all: from the first house of mechanics on.
    pub fn delicate(&self) -> bool {
        self.all().any(|(_, b)| b.kind == Kind::House && b.level > 1 && b.people > 0)
    }
    /// Half points of strain a house gets in the next minute.
    pub fn strains(&self, house: u16) -> i8 {
        if self.ails(house).is_none() { return -(MORE as i8); }
        let bath = self.place_for(house, Kind::Bath).is_some_and(|n| self.opened(n));
        (if bath { MORE / 2 } else { MORE }) as i8
    }

    pub(super) fn health_minute(&mut self) {
        let now = self.now;
        self.health.safe.retain(|_, until| *until > now);
        if !self.delicate() { return; }
        let well = self.health.cases.is_empty();
        let houses: Vec<u16> = self.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).map(|(n, _)| n).collect();
        for n in houses {
            if self.health.cases.contains_key(&n) || self.health.safe.contains_key(&n) { continue; }
            let strain = self.health.strain.get(&n).copied().unwrap_or(0).saturating_add_signed(self.strains(n));
            if strain >= SICK {
                self.fall_ill(n);
            } else if strain > 0 {
                self.health.strain.insert(n, strain);
            } else {
                self.health.strain.remove(&n);
            }
        }
        if well && !self.health.cases.is_empty() { self.say(super::world::Note::Sick(self.site)); }
        self.tend();
    }

    fn fall_ill(&mut self, house: u16) {
        self.health.strain.remove(&house);
        let case = Case { since: self.now, care: Care::Waits };
        self.health.cases.insert(house, case);
        self.at(case.next(), Event::Care(house));
        self.book(Line::Sick, 1);
        self.feel(house);
    }
    /// Their mood has changed at once.
    fn feel(&mut self, house: u16) {
        if self.ask(house) {
            self.count_hands();
            self.share_energy();
        }
    }
    /// From now on they are cared for like this.
    fn care_for(&mut self, house: u16, care: Care) {
        let Some(case) = self.health.cases.get_mut(&house) else { return };
        case.care = care;
        let next = case.next();
        self.unschedule(|e| e == Event::Care(house));
        self.at(next, Event::Care(house));
    }

    /// Somebody has arrived at a house, or its people are well again.
    pub(super) fn care(&mut self, house: u16) {
        match self.health.cases.get(&house).map(|c| c.care) {
            Some(Care::Comes { place, .. }) => self.heal(house, place),
            Some(care) => {
                if matches!(care, Care::Treated { .. }) { self.book(Line::Treated, 1); }
                self.health.cases.remove(&house);
                self.health.safe.insert(house, self.now + SAFE);
                self.feel(house);
                self.tend();
            }
            None => {}
        }
    }
    fn heal(&mut self, house: u16, place: u16) {
        let Some(nature) = self.health.cases.get(&house).map(Case::nature) else { return };
        let quick = self.quickly(place) && nature > self.now + QUICK;
        if quick { self.stock[Medicine as usize] -= 1; }
        let until = (self.now + if quick { QUICK } else { TREAT }).min(nature);
        self.care_for(house, Care::Treated { place, until });
    }
    /// Whether a hospital can spare medicine for the next treatment.
    pub fn quickly(&self, place: u16) -> bool {
        self.building(place).is_some_and(|b| b.kind == Kind::Hospital) && self.stock[Medicine as usize] > i32::from(self.health.reserve)
    }
    /// Whether help that arrives then is any faster than waiting. Medicine is not
    /// counted on, it may be gone by then.
    fn in_time(&self, house: u16, arrives: u64) -> bool {
        self.health.cases.get(&house).is_some_and(|c| arrives + TREAT < c.nature())
    }

    /// Milliseconds somebody from this place walks to a house, if they go that far.
    pub fn walk(&self, place: u16, house: u16) -> Option<u64> {
        let (p, h) = (self.building(place)?, self.building(house)?);
        if p.kind == Kind::Depot {
            if self.depot_of(house) != Some(place) { return None; }
            return p.reach.iter().find(|r| r.0 == house).map(|r| WALK * (1 + u64::from(r.1)));
        }
        let fields = apart(p, h);
        (fields <= NEAR).then_some(WALK * (1 + fields as u64))
    }

    /// Everybody who waits gets a free bed, who has waited longest first. This
    /// changes nothing as long as nothing else has changed.
    pub(super) fn tend(&mut self) {
        let lost: Vec<u16> = self.health.cases.iter().filter(|(_, c)| c.place().is_some_and(|p| self.beds_of(p) == 0)).map(|(h, _)| *h).collect();
        for house in lost { self.care_for(house, Care::Waits); }
        self.dispatch(None);
    }
    /// Who waits, the longest first.
    fn waiting(&self) -> Vec<u16> {
        let mut list: Vec<(u64, u16)> = self.health.cases.iter().filter(|(_, c)| c.care == Care::Waits).map(|(h, c)| (c.since, *h)).collect();
        list.sort_unstable();
        list.into_iter().map(|l| l.1).collect()
    }
    /// Send doctors and ambulances. One of these may be on the road and free
    /// again: its station and the field where it stands. Tells whether it has something to do.
    fn dispatch(&mut self, free: Option<(u16, usize)>) -> bool {
        let waiting = self.waiting();
        if waiting.is_empty() { return false; }
        let places = self.surgeries();
        let mut cars: Vec<(u16, Ways)> = Vec::new();
        let mut looked = false;
        let mut used = false;
        for house in waiting {
            let near = places.iter().filter(|p| self.free_bed(**p)).filter_map(|p| Some((self.walk(*p, house)?, *p))).filter(|(ms, _)| self.in_time(house, self.now + ms)).min();
            if let Some((ms, place)) = near {
                self.care_for(house, Care::Comes { place, until: self.now + ms });
                continue;
            }
            if !looked {
                looked = true;
                cars = self.all().filter(|(n, b)| b.kind == Kind::Ambulance && b.on && !self.health.cars.contains_key(n))
                    .map(|(n, b)| (n, match free { Some((s, here)) if s == n => self.ways(&[here]), _ => self.ways(&self.street_doors(b)) })).collect();
            }
            let Some((ms, station, door)) = cars.iter().filter_map(|(n, ways)| { let (ms, i) = self.nearest(ways, house)?; Some((ms, *n, i)) }).min() else { continue };
            let Some((more, place, _)) = self.road_bed(&self.ways(&[door]), house) else { continue };
            if !self.in_time(house, self.now + 2 * STOP + u64::from(ms) + u64::from(more)) { continue; }
            let Some(k) = cars.iter().position(|c| c.0 == station) else { continue };
            let ride = self.ride(&cars[k].1, door, STOP, 100);
            cars.remove(k);
            used |= free.is_some_and(|f| f.0 == station);
            self.care_for(house, Care::Rides { station, place });
            self.drive(station, Errand::Fetch(house), ride);
        }
        used
    }
    /// The nearest bed by road that is free or kept for these people.
    fn road_bed(&self, ways: &Ways, house: u16) -> Option<(u32, u16, usize)> {
        let mine = self.health.cases.get(&house).and_then(Case::place);
        self.all().filter(|(_, b)| matches!(b.kind, Kind::Practice | Kind::Hospital)).map(|(n, _)| n).filter(|n| mine == Some(*n) || self.free_bed(*n))
            .filter_map(|n| { let (ms, i) = self.nearest(ways, n)?; Some((ms, n, i)) }).min()
    }
    fn drive(&mut self, station: u16, errand: Errand, ride: Ride) {
        self.at(ride.until, Event::Rescue(station));
        self.health.cars.insert(station, Ambulance { errand, ride });
    }

    /// An ambulance is where it wanted to go.
    pub(super) fn rescue(&mut self, station: u16) {
        let Some(car) = self.health.cars.remove(&station) else { return };
        let here = car.ride.end();
        // They may be well already, or the house is gone.
        let ours = |w: &World, house: u16| match w.health.cases.get(&house).map(|c| c.care) {
            Some(Care::Rides { station: s, place }) if s == station => Some(place),
            _ => None,
        };
        match car.errand {
            Errand::Fetch(house) if ours(self, house).is_some() => {
                let ways = self.ways(&[here]);
                let bed = self.road_bed(&ways, house).filter(|(ms, _, _)| self.in_time(house, self.now + STOP + u64::from(*ms)));
                if let Some((_, place, door)) = bed {
                    self.care_for(house, Care::Rides { station, place });
                    let ride = self.ride(&ways, door, STOP, 100);
                    self.drive(station, Errand::Bring(house), ride);
                    return;
                }
                self.care_for(house, Care::Waits);
            }
            Errand::Bring(house) => {
                if let Some(place) = ours(self, house) { self.heal(house, place); }
            }
            Errand::Home if !car.ride.stuck => {
                self.tend();
                return;
            }
            _ => {}
        }
        if self.building(station).is_some_and(|b| b.on) && self.dispatch(Some((station, here))) { return; }
        let ways = self.ways(&[here]);
        let ride = match self.nearest(&ways, station) {
            Some((_, door)) => self.ride(&ways, door, STOP, 100),
            None => self.stand(here, LOOK),
        };
        self.drive(station, Errand::Home, ride);
    }

    pub(super) fn keep_medicine(&mut self, n: u16) -> Result<(), Refused> {
        self.health.reserve = n.min(RESERVES);
        Ok(())
    }

    /// A building is taken away. Whoever had a bed there waits for another one.
    pub(super) fn health_remove(&mut self, n: u16) {
        let h = &mut self.health;
        h.strain.remove(&n);
        h.safe.remove(&n);
        if h.cases.remove(&n).is_some() { self.unschedule(|e| e == Event::Care(n)); }
        if self.health.cars.remove(&n).is_some() { self.unschedule(|e| e == Event::Rescue(n)); }
        let lost: Vec<u16> = self.health.cases.iter().filter(|(_, c)| c.place() == Some(n) || matches!(c.care, Care::Rides { station, .. } if station == n)).map(|(h, _)| *h).collect();
        for house in lost { self.care_for(house, Care::Waits); }
    }

    /// The way of a doctor from a place to a house, for the picture.
    pub fn care_way(&self, place_: u16, house: u16) -> Vec<[i32; 2]> {
        let Some(p) = self.building(place_) else { return Vec::new() };
        let ways = self.ways(&self.street_doors(p));
        let Some((_, end)) = self.nearest(&ways, house) else { return Vec::new() };
        self.timetable(&ways, end).0.into_iter().map(|i| place(usize::from(i))).collect()
    }
    /// How long the one has waited who waits longest.
    pub fn longest_wait(&self) -> Option<u64> {
        self.health.cases.values().filter(|c| c.care == Care::Waits).map(|c| self.now - c.since).max()
    }
}

impl Health {
    pub(super) fn sound(&self, w: &World) -> bool {
        let home = |n: u16| w.building(n).is_some_and(|b| b.kind == Kind::House && b.people > 0);
        let station = |n: u16| w.building(n).is_some_and(|b| b.kind == Kind::Ambulance);
        let taken = |n: u16| self.cases.values().filter(|c| c.place() == Some(n)).count();
        self.reserve <= RESERVES
            && self.strain.iter().all(|(n, s)| home(*n) && (1..SICK).contains(s) && !self.cases.contains_key(n))
            && self.safe.iter().all(|(n, t)| home(*n) && *t <= w.now + SAFE && !self.cases.contains_key(n))
            && self.cases.iter().all(|(n, c)| {
                let on = match c.care {
                    Care::Rides { station, .. } => self.cars.get(&station).is_some_and(|a| matches!(a.errand, Errand::Fetch(h) | Errand::Bring(h) if h == *n)),
                    _ => true,
                };
                home(*n) && on && c.since <= w.now && c.next() >= w.now && c.next() <= c.nature() && c.place().is_none_or(|p| taken(p) <= w.beds_of(p))
            })
            && self.cars.iter().all(|(n, a)| station(*n) && a.ride.sound(w) && (!a.ride.stuck || a.errand == Errand::Home))
    }
}
