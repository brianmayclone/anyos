//! Thieves, patrols, investigators and the book of cases.

use alloc::collections::BTreeMap;

use super::health::{read_ride, write_ride};
use super::{In, Out, World, LATEST};
use crate::rules::security::{Beat, Crime, File, Hide, Patrol, Phase, Security, Sleuth, Trail, ENDS, FILES, TOUR};

const PHASES: [Phase; 5] = [Phase::Lurk, Phase::Scout, Phase::Sneak, Phase::Grab, Phase::Flee];
const TRAILS: [Trail; 3] = [Trail::Hide, Trail::Traces, Trail::Home];

pub(super) fn write(o: &mut Out, s: &Security) {
    [s.nights, s.dusk, s.dawn].iter().for_each(|n| o.num(u64::from(*n)));
    o.num(u64::from(s.crime.is_some()));
    if let Some(c) = &s.crime {
        [u64::from(c.depot), u64::from(c.gang), c.phase as u64, c.next].iter().for_each(|n| o.num(*n));
        o.good(c.loot);
        write_ride(o, &c.ride);
    }
    o.num(s.thefts.len() as u64);
    for (n, k) in &s.thefts { [u64::from(*n), u64::from(*k)].iter().for_each(|n| o.num(*n)); }
    o.num(s.scouted.map_or(0, |d| u64::from(d.0) + 1));
    o.num(s.scouted.map_or(0, |d| u64::from(d.1)));
    o.good(s.hide.map(|h| h.loot));
    if let Some(h) = s.hide { [u64::from(h.field), u64::from(h.depot), h.until].iter().for_each(|n| o.num(*n)); }
    o.num(s.tours.len() as u64);
    for (n, t) in &s.tours {
        o.num(u64::from(*n));
        o.num(t.len() as u64);
        t.iter().for_each(|d| o.num(u64::from(*d)));
    }
    o.num(s.patrols.len() as u64);
    for (n, p) in &s.patrols {
        let (kind, depot) = match p.beat { Beat::Home => (0, 0), Beat::Chase => (1, 0), Beat::Depot(d) => (2, d) };
        [u64::from(*n), kind, u64::from(depot)].iter().for_each(|n| o.num(*n));
        write_ride(o, &p.ride);
    }
    o.num(s.sleuths.len() as u64);
    for (n, x) in &s.sleuths {
        [u64::from(*n), x.trail as u64].iter().for_each(|n| o.num(*n));
        write_ride(o, &x.ride);
    }
    s.vault.iter().for_each(|n| o.num(u64::from(*n)));
    o.num(s.files.len() as u64);
    for f in &s.files {
        [f.when, u64::from(f.depot), u64::from(f.gang), f.end as u64].iter().for_each(|n| o.num(*n));
        o.good(f.loot);
    }
}

pub(super) fn read(i: &mut In, w: &World) -> Option<Security> {
    let most = u64::from(u32::MAX);
    let slots = w.buildings.len() as u64;
    let mut s = Security { nights: i.upto(most)? as u32, dusk: i.upto(most)? as u32, dawn: i.upto(most)? as u32, ..Security::default() };
    if i.upto(1)? == 1 {
        let (depot, gang, phase, next) = (i.small(65535)?, i.upto(1)? == 1, PHASES[i.upto(4)? as usize], i.upto(LATEST)?);
        let loot = i.load()?;
        s.crime = Some(Crime { depot, gang, phase, ride: read_ride(i, w)?, loot, next });
    }
    for _ in 0..i.upto(slots)? {
        if s.thefts.insert(i.small(65535)?, i.upto(255)? as u8).is_some() { return None; }
    }
    let (scouted, night) = (i.upto(65536)?, i.upto(most)? as u32);
    s.scouted = scouted.checked_sub(1).map(|n| (n as u16, night));
    if let Some(loot) = i.load()? {
        s.hide = Some(Hide { loot, field: i.small(65535)?, depot: i.small(65535)?, until: i.upto(LATEST)? });
    }
    for _ in 0..i.upto(slots)? {
        let n = i.small(65535)?;
        let mut tour = alloc::vec::Vec::new();
        for _ in 0..i.upto(TOUR as u64)? { tour.push(i.small(65535)?); }
        if s.tours.insert(n, tour).is_some() { return None; }
    }
    for _ in 0..i.upto(slots)? {
        let (n, kind, depot) = (i.small(65535)?, i.upto(2)?, i.small(65535)?);
        let beat = [Beat::Home, Beat::Chase, Beat::Depot(depot)][kind as usize];
        if s.patrols.insert(n, Patrol { beat, ride: read_ride(i, w)? }).is_some() { return None; }
    }
    for _ in 0..i.upto(slots)? {
        let (n, trail) = (i.small(65535)?, TRAILS[i.upto(2)? as usize]);
        if s.sleuths.insert(n, Sleuth { trail, ride: read_ride(i, w)? }).is_some() { return None; }
    }
    for n in &mut s.vault { *n = i.small(60_000)?; }
    for _ in 0..i.upto(FILES as u64)? {
        let (when, depot, gang, end) = (i.upto(w.now)?, i.small(65535)?, i.upto(1)? == 1, ENDS[i.upto(ENDS.len() as u64 - 1)? as usize]);
        s.files.push_back(File { when, depot, gang, end, loot: i.load()? });
    }
    s.sound(w).then_some(s)
}

/// When thieves, patrols and investigators go on. Each has exactly one event:
/// 0 is the crime of an isle, 1 a patrol and 2 an investigator.
pub(super) fn scheduled(w: &mut World) -> BTreeMap<(u8, u8, u16), u64> {
    let mut all = BTreeMap::new();
    w.everywhere(|w| {
        let s = &w.security;
        all.extend(s.crime.iter().map(|c| ((w.here, 0, 0), c.next)));
        all.extend(s.patrols.iter().map(|(n, p)| ((w.here, 1, *n), p.ride.until)));
        all.extend(s.sleuths.iter().map(|(n, x)| ((w.here, 2, *n), x.ride.until)));
    });
    all
}
