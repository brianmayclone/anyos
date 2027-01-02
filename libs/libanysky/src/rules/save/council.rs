//! Heaps on the streets, the sweepers and the quarter that goes first.

use alloc::collections::BTreeMap;

use super::{In, Out, World, LATEST, MOST};
use crate::rules::council::{Council, Sweep, HEAPS, PIECE};
use crate::rules::Kind;

pub(super) fn write(o: &mut Out, c: &Council) {
    let maybe = |n: Option<u16>| n.map_or(0, |n| u64::from(n) + 1);
    o.num(c.heaps.len() as u64);
    c.heaps.iter().for_each(|n| o.num(u64::from(*n)));
    o.num(u64::from(c.loose));
    for (s, at) in c.sweeps.iter().zip(c.at) {
        o.num(maybe(at));
        o.num(s.map_or(0, |s| s.until));
        if let Some(s) = s {
            [u64::from(s.field), maybe(s.from), s.since].iter().for_each(|n| o.num(*n));
        }
    }
    o.num(c.first.map_or(0, |f| f.1));
    o.num(c.first.map_or(0, |f| u64::from(f.0)));
    o.num(c.emptied.len() as u64);
    for (n, at) in &c.emptied {
        o.num(u64::from(*n));
        o.num(*at);
    }
    o.num(c.swept);
}

pub(super) fn read(i: &mut In, w: &World) -> Option<Council> {
    let mut c = Council::default();
    let field = w.fields.len() as u64;
    let maybe = |n: u64| n.checked_sub(1).map(|n| n as u16);
    for _ in 0..i.upto(HEAPS as u64)? {
        if !c.heaps.insert(i.small(field - 1)?) { return None; }
    }
    c.loose = i.upto(u64::from(PIECE) - 1)? as u32;
    for k in 0..c.sweeps.len() {
        c.at[k] = maybe(i.upto(field)?);
        let until = i.upto(LATEST)?;
        if until > 0 {
            c.sweeps[k] = Some(Sweep { until, field: i.small(field - 1)?, from: maybe(i.upto(field)?), since: i.upto(w.now)? });
        }
    }
    let (until, at) = (i.upto(LATEST)?, i.small(field - 1)?);
    c.first = (until > 0).then_some((at, until));
    for _ in 0..i.upto(w.buildings.len() as u64)? {
        let n = i.small(65535)?;
        w.building(n).filter(|b| b.kind == Kind::House)?;
        if c.emptied.insert(n, i.upto(w.now)?).is_some() { return None; }
    }
    c.swept = i.upto(MOST as u64)?;
    c.sound(w).then_some(c)
}

/// When each heap is gone. Every sweep must have exactly one event.
pub(super) fn scheduled(w: &mut World) -> BTreeMap<(u8, u8), u64> {
    let mut all = BTreeMap::new();
    w.everywhere(|w| { all.extend(w.council.sweeps.iter().enumerate().filter_map(|(k, s)| Some(((w.here, k as u8), s.as_ref()?.until)))); });
    all
}
