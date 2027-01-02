//! Strain, the sick, their beds and the ambulances.

use alloc::collections::BTreeMap;

use super::{In, Out, World, LATEST};
use crate::rules::health::{Ambulance, Care, Case, Errand, Health, RESERVES, SAFE, SICK};
use crate::rules::rides::Ride;
use crate::rules::waste::STOP;

pub(super) fn write_ride(o: &mut Out, r: &Ride) {
    [r.since, r.until, u64::from(r.stuck), r.route.len() as u64].iter().for_each(|n| o.num(*n));
    for (at, ms) in r.route.iter().zip(&r.times) {
        o.num(u64::from(*at));
        o.num(u64::from(*ms));
    }
}
pub(super) fn read_ride(i: &mut In, w: &World) -> Option<Ride> {
    let mut r = Ride { since: i.upto(w.now + STOP)?, until: i.upto(LATEST)?, stuck: i.upto(1)? == 1, route: Default::default(), times: Default::default() };
    let fields = w.fields.len() as u64;
    for _ in 0..i.upto(fields)? {
        r.route.push(i.small(fields - 1)?);
        r.times.push(i.upto(u64::from(u32::MAX))? as u32);
    }
    r.sound(w).then_some(r)
}

pub(super) fn write(o: &mut Out, h: &Health) {
    o.num(h.strain.len() as u64);
    for (n, s) in &h.strain { [u64::from(*n), u64::from(*s)].iter().for_each(|n| o.num(*n)); }
    o.num(h.safe.len() as u64);
    for (n, t) in &h.safe { [u64::from(*n), *t].iter().for_each(|n| o.num(*n)); }
    o.num(h.cases.len() as u64);
    for (n, c) in &h.cases {
        let (kind, a, b) = match c.care {
            Care::Waits => (0, 0, 0),
            Care::Comes { place, until } => (1, place, until),
            Care::Rides { station, place } => (2, place, u64::from(station)),
            Care::Treated { place, until } => (3, place, until),
        };
        [u64::from(*n), c.since, kind, u64::from(a), b].iter().for_each(|n| o.num(*n));
    }
    o.num(h.cars.len() as u64);
    for (n, a) in &h.cars {
        let (kind, house) = match a.errand { Errand::Home => (0, 0), Errand::Fetch(h) => (1, h), Errand::Bring(h) => (2, h) };
        [u64::from(*n), kind, u64::from(house)].iter().for_each(|n| o.num(*n));
        write_ride(o, &a.ride);
    }
    o.num(u64::from(h.reserve));
}

pub(super) fn read(i: &mut In, w: &World) -> Option<Health> {
    let mut h = Health::default();
    let slots = w.buildings.len() as u64;
    for _ in 0..i.upto(slots)? {
        if h.strain.insert(i.small(65535)?, i.upto(u64::from(SICK))? as u8).is_some() { return None; }
    }
    for _ in 0..i.upto(slots)? {
        if h.safe.insert(i.small(65535)?, i.upto(w.now + SAFE)?).is_some() { return None; }
    }
    for _ in 0..i.upto(slots)? {
        let (n, since, kind, place, b) = (i.small(65535)?, i.upto(w.now)?, i.upto(3)?, i.small(65535)?, i.upto(LATEST)?);
        let care = match kind {
            0 => Care::Waits,
            1 => Care::Comes { place, until: b },
            2 => Care::Rides { station: u16::try_from(b).ok()?, place },
            _ => Care::Treated { place, until: b },
        };
        if h.cases.insert(n, Case { since, care }).is_some() { return None; }
    }
    for _ in 0..i.upto(slots)? {
        let (n, kind, house) = (i.small(65535)?, i.upto(2)?, i.small(65535)?);
        let errand = match kind { 0 => Errand::Home, 1 => Errand::Fetch(house), _ => Errand::Bring(house) };
        if h.cars.insert(n, Ambulance { errand, ride: read_ride(i, w)? }).is_some() { return None; }
    }
    h.reserve = i.small(u64::from(RESERVES))?;
    h.sound(w).then_some(h)
}

/// When something happens to the sick, and when an ambulance arrives. Each has exactly one event.
#[allow(clippy::type_complexity)]
pub(super) fn scheduled(w: &mut World) -> (BTreeMap<(u8, u16), u64>, BTreeMap<(u8, u16), u64>) {
    let (mut cases, mut cars) = (BTreeMap::new(), BTreeMap::new());
    w.everywhere(|w| {
        cases.extend(w.health.cases.iter().map(|(n, c)| ((w.here, *n), c.next())));
        cars.extend(w.health.cars.iter().map(|(n, a)| ((w.here, *n), a.ride.until)));
    });
    (cases, cars)
}
