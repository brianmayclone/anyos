//! Bins, waste yards and their vans.

use alloc::collections::BTreeMap;

use super::{In, Out, World, LATEST, MOST};
use crate::rules::waste::{bin, Van, Waste, HEAP, LOAD, STOP};
use crate::rules::Kind;

pub(super) fn write(o: &mut Out, s: &Waste) {
    for list in [&s.bins, &s.raw] {
        o.num(list.len() as u64);
        for (n, amount) in list {
            o.num(u64::from(*n));
            o.num(u64::from(*amount));
        }
    }
    o.num(s.vans.len() as u64);
    for (n, v) in &s.vans {
        [u64::from(*n), u64::from(v.load), v.to.map_or(0, |n| u64::from(n) + 1), u64::from(v.stuck), v.since, v.until, v.route.len() as u64].iter().for_each(|n| o.num(*n));
        for (at, ms) in v.route.iter().zip(&v.times) {
            o.num(u64::from(*at));
            o.num(u64::from(*ms));
        }
    }
    [s.made, s.lost, s.over, s.sorted].iter().for_each(|n| o.num(*n));
}

pub(super) fn read(i: &mut In, w: &World) -> Option<Waste> {
    let mut s = Waste::default();
    let (fields, slots) = (w.fields.len() as u64, w.buildings.len() as u64);
    for _ in 0..i.upto(slots)? {
        let n = i.small(65535)?;
        let b = w.building(n).filter(|b| b.kind == Kind::House)?;
        if s.bins.insert(n, i.upto(u64::from(bin(b.level)))? as u32).is_some() { return None; }
    }
    let yard = |n: u16| w.building(n).is_some_and(|b| b.kind == Kind::WasteYard);
    for _ in 0..i.upto(slots)? {
        let n = i.small(65535)?;
        if !yard(n) || s.raw.insert(n, i.upto(u64::from(HEAP))? as u32).is_some() { return None; }
    }
    for _ in 0..i.upto(slots)? {
        let n = i.small(65535)?;
        let mut v = Van {
            load: i.upto(u64::from(LOAD))? as u32, to: i.upto(65536)?.checked_sub(1).map(|n| n as u16), stuck: i.upto(1)? == 1,
            since: i.upto(w.now + STOP)?, until: i.upto(LATEST)?, route: Default::default(), times: Default::default(),
        };
        for _ in 0..i.upto(fields)? {
            v.route.push(i.small(fields - 1)?);
            v.times.push(i.upto(u64::from(u32::MAX))? as u32);
        }
        if !yard(n) || !v.sound(w) || s.vans.insert(n, v).is_some() { return None; }
    }
    [s.made, s.lost, s.over, s.sorted] = [i.upto(MOST as u64)?, i.upto(MOST as u64)?, i.upto(MOST as u64)?, i.upto(MOST as u64)?];
    Some(s)
}

/// When each van arrives. Every one must have exactly one event.
pub(super) fn scheduled(w: &mut World) -> BTreeMap<(u8, u16), u64> {
    let mut all = BTreeMap::new();
    w.everywhere(|w| { all.extend(w.waste.vans.iter().map(|(n, v)| ((w.here, *n), v.until))); });
    all
}
