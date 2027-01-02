//! Veins, what the dowser found, and which beds belong to a pump.

use super::{In, Out, World};
use crate::rules::island::SIDE;
use crate::rules::springs::{Pull, Springs, Vein, Walk, WALK};

const FIELDS: u64 = (SIDE * SIDE) as u64;
const AREAS: u64 = FIELDS / 64;

pub(super) fn write(o: &mut Out, s: &Springs) {
    o.num(s.veins.len() as u64);
    for v in &s.veins {
        [u64::from(v.at), u64::from(v.gives), u64::from(v.found)].iter().for_each(|n| o.num(*n));
    }
    o.num(s.searched.len() as u64);
    for (area, pull) in &s.searched {
        o.num(u64::from(*area));
        o.num(match pull { Pull::Still => 0, Pull::Strong => 1, Pull::Weak([x, y]) => 2 + ((x + 1) + (y + 1) * 3) as u64 });
    }
    o.num(s.walk.map_or(0, |w| u64::from(w.area) + 1));
    if let Some(w) = s.walk {
        o.num(w.since);
    }
    o.num(s.beds.len() as u64);
    s.beds.iter().for_each(|i| o.num(u64::from(*i)));
}

pub(super) fn read(i: &mut In, w: &World) -> Option<Springs> {
    let mut s = Springs::default();
    for _ in 0..i.upto(16)? {
        let v = Vein { at: i.small(FIELDS - 1)?, gives: i.small(90)?, found: i.upto(1)? == 1 };
        if !matches!(v.gives, 40 | 60 | 90) || s.veins.iter().any(|o| o.at == v.at) {
            return None;
        }
        s.veins.push(v);
    }
    for _ in 0..i.upto(AREAS)? {
        let area = i.upto(AREAS - 1)? as u8;
        let pull = match i.upto(10)? {
            0 => Pull::Still,
            1 => Pull::Strong,
            6 => return None,
            n => Pull::Weak([((n - 2) % 3) as i8 - 1, ((n - 2) / 3) as i8 - 1]),
        };
        if s.searched.insert(area, pull).is_some() {
            return None;
        }
    }
    if let Some(area) = i.upto(AREAS)?.checked_sub(1) {
        let since = i.upto(w.now)?;
        let until = since + WALK;
        if until < w.now || s.searched.contains_key(&(area as u8)) {
            return None;
        }
        s.walk = Some(Walk { area: area as u8, since, until });
    }
    for _ in 0..i.upto(FIELDS)? {
        if !s.beds.insert(i.small(FIELDS - 1)?) {
            return None;
        }
    }
    Some(s)
}
