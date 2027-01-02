//! What no bin has room for lies on the streets, and the town office sends
//! somebody with a broom. Lifted to a town hall it sends three. Waste stays
//! waste on this way: the sweepers bring it to the yard, or over the edge.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::goods::Good::{self, *};
use super::island::{index, inside, place, Top};
use super::kinds::Kind;
use super::mood::apart;
use super::time::Event;
use super::waste::{HEAP, TOWN};
use super::world::{Building, World};
use super::Refused;
use crate::math::hash2;

/// One heap is a whole piece of waste. So many lie on one isle at most, the rest blows away.
pub const PIECE: u32 = 1000;
pub const HEAPS: usize = 64;
/// How far from its house a heap falls, and how far people see one.
pub const SEEN: i32 = 4;
/// What one sweeper needs for a heap, the way there included.
pub const SWEEP: u64 = 20_000;
/// Sweepers of a town hall. An office has one.
pub const SWEEPERS: usize = 3;
/// A quarter that goes first: how far it reaches and how long.
pub const QUARTER: i32 = 8;
pub const FIRST: u64 = 300_000;
/// How long a house is glad about an empty bin.
const FRESH: u64 = 360_000;
/// What the town hall costs.
pub const HALL: (i64, &[(Good, u16)]) = (1200, &[(Steel, 20), (Brass, 12)]);

/// One heap a sweeper is at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sweep {
    pub field: u16,
    /// Where they came from: the last heap. The first time it is the office.
    pub from: Option<u16>,
    pub since: u64,
    pub until: u64,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Council {
    /// Road fields with a heap.
    pub heaps: BTreeSet<u16>,
    /// Waste that is not enough for a heap yet.
    pub loose: u32,
    pub sweeps: [Option<Sweep>; SWEEPERS],
    /// Where each sweeper was last.
    pub at: [Option<u16>; SWEEPERS],
    /// The field in the middle of the quarter that goes first, and until when.
    pub first: Option<(u16, u64)>,
    /// House: when a van emptied its bin.
    pub emptied: BTreeMap<u16, u64>,
    pub swept: u64,
    /// Fields the sweepers get to and the waste yard they bring everything to. Not saved.
    near: BTreeSet<u16>,
    yard: Option<u16>,
}

/// How far apart two fields are, the longer side counts.
fn wide([x, y]: [i32; 2], [a, b]: [i32; 2]) -> i32 {
    (x - a).abs().max((y - b).abs())
}

/// Sweepers of an office of this level.
pub fn sweepers(level: u8) -> usize {
    if level > 1 { SWEEPERS } else { 1 }
}

/// What an office of this level is called.
pub fn title(level: u8) -> &'static str {
    if level > 1 { "Rathaus" } else { Kind::Council.spec().name }
}

impl World {
    /// The only office of this isle.
    pub fn council_here(&self) -> Option<(u16, &Building)> {
        self.all().find(|(_, b)| b.kind == Kind::Council)
    }
    pub fn living(&self) -> u32 {
        self.all().filter(|(_, b)| b.kind == Kind::House).map(|(_, b)| u32::from(b.people)).sum()
    }
    /// Whether enough people live here for bins. Asked for every house, so it
    /// stops counting as soon as there are enough.
    pub(super) fn is_town(&self) -> bool {
        let mut people = 0;
        self.all().any(|(_, b)| {
            people += if b.kind == Kind::House { u32::from(b.people) } else { 0 };
            people >= TOWN
        })
    }
    /// Whether an office may be founded here at all.
    pub(super) fn council_needs(&self) -> Result<(), Refused> {
        if self.council_here().is_some() {
            return Err(Refused::Second);
        }
        if !self.is_town() && !self.anywhere { Err(Refused::Few) } else { Ok(()) }
    }

    pub fn can_upgrade_council(&self, n: u16) -> Result<(), Refused> {
        self.building(n).filter(|b| b.kind == Kind::Council && b.level == 1).ok_or(Refused::Nothing)?;
        if self.crowns < HALL.0 {
            return Err(Refused::Crowns);
        }
        HALL.1.iter().find(|(g, n)| self.stock[*g as usize] < i32::from(*n)).map_or(Ok(()), |(g, _)| Err(Refused::Missing(*g)))
    }
    pub(super) fn upgrade_council(&mut self, n: u16) -> Result<(), Refused> {
        self.can_upgrade_council(n)?;
        self.pay(HALL.0, HALL.1)?;
        self.building_mut(n).ok_or(Refused::Nothing)?.level = 2;
        self.changed = self.changed.wrapping_add(1);
        self.send_sweepers();
        Ok(())
    }

    /// The quarter around this field goes first for a while.
    pub(super) fn prefer(&mut self, x: i32, y: i32) -> Result<(), Refused> {
        if !inside(x, y) {
            return Err(Refused::Nothing);
        }
        self.council_here().ok_or(Refused::NoOffice)?;
        self.council.first = Some((index(x, y) as u16, self.now + FIRST));
        Ok(())
    }
    /// The middle of the quarter that goes first now.
    pub fn preferred(&self) -> Option<([i32; 2], u64)> {
        self.council.first.filter(|f| f.1 > self.now).map(|(i, until)| (place(usize::from(i)), until))
    }

    /// Heaps the people of a house look at.
    pub fn heaps_near(&self, house: u16) -> usize {
        let Some(h) = self.building(house).filter(|_| !self.council.heaps.is_empty()) else { return 0 };
        self.council.heaps.iter().filter(|i| beside(h, place(usize::from(**i)))).count()
    }
    /// Points for an empty bin, and points lost by a full one and by heaps.
    pub fn tidiness(&self, house: u16) -> (u8, u8) {
        let glad = self.council.emptied.get(&house).is_some_and(|t| self.now - t < FRESH);
        let full = self.waste.bins.contains_key(&house) && self.bin_fill(house) >= 1000;
        (4 * u8::from(glad), 4 * u8::from(full) + 2 * self.heaps_near(house).min(4) as u8)
    }

    /// A bin had no room for this much.
    pub(super) fn spill(&mut self, house: u16, much: u32) {
        self.council.loose += much;
        let mut fell = false;
        while self.council.loose >= PIECE {
            self.council.loose -= PIECE;
            match self.place_for_heap(house) {
                Some(i) => { self.council.heaps.insert(i); fell = true; }
                None => self.waste.lost += u64::from(PIECE),
            }
        }
        if fell { self.send_sweepers(); }
    }
    /// A free road field near the house, otherwise where people meet.
    fn place_for_heap(&self, house: u16) -> Option<u16> {
        if self.council.heaps.len() >= HEAPS { return None; }
        let count = self.council.heaps.len() as u32;
        let around = |b: &Building| {
            let [w, h] = b.size();
            let (ys, xs) = (b.y - SEEN..b.y + h + SEEN, b.x - SEEN..b.x + w + SEEN);
            ys.flat_map(move |y| xs.clone().map(move |x| [x, y])).filter(|[x, y]| inside(*x, *y) && self.field(*x, *y).top == Top::Road)
                .map(|[x, y]| index(x, y) as u16).filter(|i| !self.council.heaps.contains(i))
                .min_by_key(|i| hash2(i32::from(*i), i32::from(house), count))
        };
        self.building(house).and_then(around).or_else(|| {
            self.all().filter(|(_, b)| matches!(b.kind, Kind::Tavern | Kind::Bath | Kind::SteamFountain)).find_map(|(_, b)| around(b))
        })
    }

    /// Roads or buildings have changed: a heap goes with its road, and the
    /// sweepers find out where they get to.
    pub(super) fn find_heaps(&mut self) {
        let gone: Vec<u16> = self.council.heaps.iter().copied().filter(|i| self.fields[usize::from(*i)].top != Top::Road).collect();
        for i in gone {
            self.council.heaps.remove(&i);
            self.waste.over += u64::from(PIECE);
            for slot in 0..SWEEPERS {
                if self.council.sweeps[slot].is_some_and(|s| s.field == i) { self.stop_sweep(slot); }
            }
        }
        (self.council.near, self.council.yard) = (BTreeSet::new(), None);
        let Some((_, b)) = self.council_here() else { return };
        let ways = self.ways(&self.street_doors(b));
        let yards = self.all().filter(|(_, b)| b.kind == Kind::WasteYard);
        let yard = yards.filter_map(|(n, _)| Some((self.nearest(&ways, n)?.0, n))).min().map(|y| y.1);
        let near = (0..self.fields.len()).filter(|i| ways.reached(*i)).map(|i| i as u16).collect();
        (self.council.near, self.council.yard) = (near, yard);
        self.send_sweepers();
    }
    /// The waste yard that gets what was swept.
    pub fn sweep_yard(&self) -> Option<u16> {
        self.council.yard
    }
    /// Whether the office stands at a road.
    pub fn council_open(&self) -> bool {
        !self.council.near.is_empty()
    }

    /// Everybody who has nothing to do takes the next heap.
    fn send_sweepers(&mut self) {
        let Some((_, b)) = self.council_here().filter(|(_, b)| b.on) else { return };
        for slot in 0..sweepers(b.level) {
            if self.council.sweeps[slot].is_some() { continue; }
            let from = self.council.at[slot];
            let Some(field) = self.next_heap(from) else { return };
            let (since, until) = (self.now, self.now + SWEEP);
            self.council.sweeps[slot] = Some(Sweep { field, from, since, until });
            self.at(until, Event::Swept(slot as u8));
        }
    }
    /// First the quarter that was asked for, then where most of them lie, then the nearest.
    fn next_heap(&self, from: Option<u16>) -> Option<u16> {
        let first = self.preferred().map(|f| f.0);
        let here = place(usize::from(from.or_else(|| self.council.near.first().copied())?));
        let c = &self.council;
        c.heaps.iter().copied().filter(|i| c.near.contains(i) && !c.sweeps.iter().flatten().any(|s| s.field == *i)).min_by_key(|i| {
            let at = place(usize::from(*i));
            let many = c.heaps.iter().filter(|k| wide(at, place(usize::from(**k))) <= SEEN).count();
            (first.is_none_or(|f| wide(f, at) > QUARTER), core::cmp::Reverse(many), (at[0] - here[0]).abs() + (at[1] - here[1]).abs(), *i)
        })
    }
    /// A heap is gone.
    pub(super) fn swept(&mut self, slot: u8) {
        let Some(s) = self.council.sweeps.get_mut(usize::from(slot)).and_then(Option::take) else { return };
        self.council.at[usize::from(slot)] = Some(s.field);
        if self.council.heaps.remove(&s.field) {
            self.council.swept += 1;
            if let Some(yard) = self.council.yard {
                let heap = self.waste.raw.entry(yard).or_insert(0);
                let fits = PIECE.min(HEAP.saturating_sub(*heap));
                *heap += fits;
                self.waste.over += u64::from(PIECE - fits);
                self.begin(yard);
            } else {
                self.waste.over += u64::from(PIECE);
            }
        }
        self.send_sweepers();
    }
    fn stop_sweep(&mut self, slot: usize) {
        let here = self.here;
        self.council.sweeps[slot] = None;
        self.calendar.heap.retain(|e| e.0 .2 != here || e.0 .3 != Event::Swept(slot as u8));
    }

    /// The office is taken away, or a house that had a bin.
    pub(super) fn council_remove(&mut self, n: u16, kind: Kind) {
        self.council.emptied.remove(&n);
        if kind == Kind::Council {
            (0..SWEEPERS).for_each(|slot| self.stop_sweep(slot));
            (self.council.at, self.council.first) = ([None; SWEEPERS], None);
        }
    }

    /// Fields from where a sweeper came to the heap they are at, for the picture.
    pub fn sweep_way(&self, slot: usize) -> Vec<[i32; 2]> {
        let Some(s) = self.council.sweeps.get(slot).copied().flatten() else { return Vec::new() };
        let starts = match s.from {
            Some(i) => alloc::vec![usize::from(i)],
            None => self.council_here().map_or(Vec::new(), |(_, b)| self.street_doors(b)),
        };
        let ways = self.ways(&starts);
        let end = usize::from(s.field);
        if !ways.reached(end) { return alloc::vec![place(end)]; }
        self.timetable(&ways, end).0.into_iter().map(|i| place(usize::from(i))).collect()
    }
}

/// Whether a field is so close to a house that its people see what lies there.
fn beside(h: &Building, [x, y]: [i32; 2]) -> bool {
    apart(h, &Building::new(Kind::BrassLamp, x, y, 0)) <= SEEN
}

impl Council {
    pub(super) fn sound(&self, w: &World) -> bool {
        if w.count(Kind::Council) > 1 { return false; }
        let hands = w.council_here().map_or(0, |(_, b)| sweepers(b.level));
        let field = |i: u16| usize::from(i) < w.fields.len();
        self.heaps.len() <= HEAPS && self.loose < PIECE
            && self.heaps.iter().all(|i| field(*i) && w.fields[usize::from(*i)].top == Top::Road)
            && self.at.iter().flatten().all(|i| field(*i)) && self.first.is_none_or(|f| field(f.0))
            && self.sweeps.iter().enumerate().all(|(k, s)| s.is_none_or(|s| {
                k < hands && self.heaps.contains(&s.field) && s.from.is_none_or(field) && s.since <= w.now && s.until >= w.now && s.until == s.since + SWEEP
                    && !self.sweeps[..k].iter().flatten().any(|o| o.field == s.field)
            }))
    }
}
