//! A reclamation job owns its trucks. Keep the exact way and its travel
//! times even when a road has changed since the truck left.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::{earth, land, In, Out, Task, World, LATEST, TRUCKS};
use crate::rules::haul::{spec, Truck};
use crate::rules::reclaim::Fill;

pub(super) fn write_fill(o: &mut Out, f: &Fill) {
    [u64::from(f.shore), u64::from(f.spent), f.plots.len() as u64].iter().for_each(|v| o.num(*v));
    for (at, bed) in &f.plots {
        o.num(u64::from(*at));
        o.num(bed.map_or(0, |l| u64::from(l) + 1));
    }
    o.num(f.corners.len() as u64);
    for (at, level) in &f.corners {
        o.num(u64::from(*at));
        o.num(u64::from(*level));
    }
    o.num(u64::from(f.required));
    for &n in &f.delivered {
        o.num(u64::from(n));
    }
    o.num(f.trucks.len() as u64);
    for t in &f.trucks {
        o.num(u64::from(t.yard));
        o.num(u64::from(t.slot));
        for &n in &t.load {
            o.num(u64::from(n));
        }
        o.num(t.since);
        o.num(t.until);
        o.num(t.route.len() as u64);
        for (&at, &ms) in t.route.iter().zip(&t.times) {
            o.num(u64::from(at));
            o.num(u64::from(ms));
        }
    }
}

pub(super) fn read_fill(i: &mut In, w: &World, version: u16) -> Option<Fill> {
    let (fields, corners, top) = (w.fields.len() as u64, w.land.len() as u64, u64::from(land::TOP));
    let mut f = Fill { shore: i.upto(top)? as u8, spent: i.upto(255)? as u8, ..Fill::default() };
    let side = earth::WIDE as u64;
    for _ in 0..i.upto(side * side)? {
        f.plots.push((i.small(fields - 1)?, i.upto(top + 1)?.checked_sub(1).map(|l| l as u8)));
    }
    for _ in 0..i.upto((side + 1) * (side + 1))? {
        f.corners.push((i.small(corners - 1)?, i.upto(top)? as u8));
    }
    // Version 17 took each load directly from stock. Keep the stone and
    // spoil already spent on the first plot; there are no deliveries yet.
    f.required = if version >= TRUCKS { i.upto(4).filter(|n| *n > 0)? as u8 } else { 1 };
    if version >= TRUCKS {
        for n in &mut f.delivered {
            *n = i.small(u64::from(u16::MAX))?;
        }
        let slots = u64::from(spec(4).trucks);
        for _ in 0..i.upto(slots * fields)? {
            let yard = i.small(u64::from(u16::MAX))?;
            let slot = i.upto(slots - 1)? as u8;
            let mut load = [0; 3];
            for n in &mut load {
                *n = i.upto(u64::from(u8::MAX))? as u8;
            }
            let (since, until) = (i.upto(w.now)?, i.upto(LATEST)?);
            let (mut route, mut times) = (Vec::new(), Vec::new());
            for _ in 0..i.upto(fields)? {
                route.push(i.small(fields - 1)?);
                times.push(i.upto(u64::from(u32::MAX))? as u32);
            }
            f.trucks.push(Truck { yard, slot, load, since, until, route, times });
        }
    }
    f.sound().then_some(f)
}

/// A yard keeps its level while a crane carries it to another isle.
pub(super) fn check_level(w: &World, level: u8) -> Option<()> {
    (level == 1 || w.knows(spec(level).topic)).then_some(())
}

/// A truck can serve only one order and must have exactly one pending
/// arrival. Check the yard after reading the buildings of every isle.
pub(super) fn scheduled(w: &mut World) -> Option<BTreeMap<(u8, u16, u8), u64>> {
    let mut trips = BTreeMap::new();
    let here = w.here;
    for k in 0..w.isles.len() as u8 {
        w.enter(k);
        for d in &w.digs {
            let Task::Fill(fill) = &d.task else { continue };
            let mut left = fill.needs().map(|(_, count)| count);
            for (n, delivered) in left.iter_mut().zip(fill.delivered) {
                *n = n.checked_sub(u32::from(delivered))?;
            }
            for t in &fill.trucks {
                if !t.sound(w) { return None; }
                for (n, carried) in left.iter_mut().zip(t.load) {
                    *n = n.checked_sub(u32::from(carried))?;
                }
                let at = if w.now < t.until { t.until } else { t.until + u64::from(*t.times.last()?) };
                if trips.insert((k, t.yard, t.slot), at).is_some() { return None; }
            }
        }
    }
    w.enter(here);
    Some(trips)
}
