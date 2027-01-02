//! The cars of a town: a click on one tells where it drives, what for and when
//! it is there.

use alloc::string::String;
use alloc::vec::Vec;

use super::session::Session;
use crate::math::*;
use crate::rules::health::Errand;
use crate::rules::rides::Ride;
use crate::rules::security::{Beat, Trail};
use crate::rules::island::place;
use crate::rules::World;

/// A car by the building it belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Car {
    Van(u16),
    Ambulance(u16),
    /// The patrol of a guard post or a precinct, and an investigator.
    Patrol(u16),
    Sleuth(u16),
}

/// When it departs and arrives, its way and the milliseconds to each field of it.
type Way<'a> = (u64, u64, &'a [u16], &'a [u32]);

impl Car {
    /// The building it belongs to.
    pub fn home(self) -> u16 {
        match self {
            Car::Van(n) | Car::Ambulance(n) | Car::Patrol(n) | Car::Sleuth(n) => n,
        }
    }
    /// All that are on the road now.
    pub fn all(w: &World) -> Vec<Car> {
        w.waste.vans.keys().map(|n| Car::Van(*n)).chain(w.health.cars.keys().map(|n| Car::Ambulance(*n)))
            .chain(w.security.patrols.keys().map(|n| Car::Patrol(*n))).chain(w.security.sleuths.keys().map(|n| Car::Sleuth(*n))).collect()
    }
    fn way(self, w: &World) -> Option<Way<'_>> {
        fn of(r: &Ride) -> Way<'_> { (r.since, r.until, &r.route, &r.times) }
        Some(match self {
            Car::Van(n) => { let v = w.waste.vans.get(&n)?; (v.since, v.until, &v.route, &v.times) }
            Car::Ambulance(n) => of(&w.health.cars.get(&n)?.ride),
            Car::Patrol(n) => of(&w.security.patrols.get(&n)?.ride),
            Car::Sleuth(n) => of(&w.security.sleuths.get(&n)?.ride),
        })
    }
    pub fn arrives(self, w: &World) -> Option<u64> {
        self.way(w).map(|v| v.1)
    }
    /// Where it is now, in the middle of its road.
    pub fn at(self, w: &World) -> Option<V3> {
        let (since, _, route, times) = self.way(w)?;
        let ms = w.now.saturating_sub(since);
        let k = times.partition_point(|t| u64::from(*t) <= ms).saturating_sub(1);
        let mid = |i: usize| { let [x, y] = place(usize::from(route[i])); [x as f32 + 0.5, y as f32 + 0.5] };
        let next = (k + 1).min(route.len() - 1);
        let f = if next > k { (ms - u64::from(times[k])) as f32 / (times[next] - times[k]).max(1) as f32 } else { 0.0 };
        let (a, b) = (mid(k), mid(next));
        let (x, z) = (mix(a[0], b[0], f), mix(a[1], b[1], f));
        Some([x, w.height_at(x, z) + 0.3, z])
    }
    pub fn name(self) -> &'static str {
        match self {
            Car::Van(_) => "Müllwagen",
            Car::Ambulance(_) => "Krankenwagen",
            Car::Patrol(_) => "Streife",
            Car::Sleuth(_) => "Ermittler",
        }
    }
    /// Where it wants to go, and what for.
    pub fn task(self, w: &World) -> (String, &'static str) {
        let house = |n: u16| say!("Haus {}", n + 1);
        let none = (String::new(), "");
        match self {
            Car::Van(n) => w.waste.vans.get(&n).map_or(none, |v| match v.to {
                Some(h) => (house(h), "Leert die Tonne"),
                None => (String::from("Müllhof"), if v.stuck { "Findet keinen Weg zurück" } else { "Bringt den Müll zum Hof" }),
            }),
            Car::Ambulance(n) => w.health.cars.get(&n).map_or(none, |c| match c.errand {
                Errand::Fetch(h) => (house(h), "Holt Kranke ab"),
                Errand::Bring(h) => {
                    let bed = w.health.cases.get(&h).and_then(|c| c.place()).and_then(|p| w.building(p));
                    (String::from(bed.map_or("Krankenhaus", |b| b.kind.spec().name)), "Bringt Kranke zur Behandlung")
                }
                Errand::Home => (String::from("Rettungswache"), if c.ride.stuck { "Findet keinen Weg zurück" } else { "Fährt heim" }),
            }),
            Car::Patrol(n) => w.security.patrols.get(&n).map_or(none, |p| match p.beat {
                Beat::Depot(d) => (say!("Lager {}", d + 1), if p.ride.stuck { "Bewacht das Tor" } else { "Auf Streife" }),
                Beat::Chase => (String::from("Fluchtweg"), if p.ride.stuck { "Sperrt den Weg" } else { "Verfolgt einen Dieb" }),
                Beat::Home => (String::from("Wache"), if p.ride.stuck { "Findet keinen Weg zurück" } else { "Geht heim" }),
            }),
            Car::Sleuth(n) => w.security.sleuths.get(&n).map_or(none, |x| match x.trail {
                Trail::Hide => (String::from("Versteck"), if x.ride.stuck { "Stellt die Beute sicher" } else { "Folgt einer Spur" }),
                Trail::Traces => (String::from("Tor des Lagers"), if x.ride.stuck { "Untersucht Spuren" } else { "Folgt einer Spur" }),
                Trail::Home => (String::from("Wache"), if x.ride.stuck { "Findet keinen Weg zurück" } else { "Geht heim" }),
            }),
        }
    }
}

impl Session {
    /// A click on the isle: a car on the road, or else a building.
    pub(super) fn choose(&mut self) {
        let below = self.below();
        self.chosen = below.and_then(|[x, y]| self.world.field(x, y).building.checked_sub(1));
        self.car = below.filter(|_| self.chosen.is_none()).and_then(|[x, y]| {
            let far = |at: V3| (at[0] - x as f32 - 0.5).abs().max((at[2] - y as f32 - 0.5).abs());
            Car::all(&self.world).into_iter().filter_map(|c| Some((far(c.at(&self.world)?), c))).filter(|c| c.0 < 0.9).min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1)
        });
    }
    /// It is at home again.
    pub(super) fn forget_car(&mut self) {
        if self.chosen.is_some() || self.car.is_some_and(|c| c.arrives(&self.world).is_none()) { self.car = None; }
    }
}
