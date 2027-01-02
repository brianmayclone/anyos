//! What people throw away. Every house fills its bin, a steam van of the waste
//! yard empties it, and the yard sorts what comes in: one half goes to the
//! compost works, the other feeds the fire of the waste power plant.
//! All amounts are thousandths of a piece, so that nothing gets lost in between.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::carts::{FAR, PACE, PAVED};
use super::goods::Good;
use super::island::{index, inside, place};
use super::kinds::Kind;
use super::land::Lie;
use super::links::between;
use super::people::beds;
use super::time::Event;
use super::world::{Building, World};

/// What everybody throws away in half a minute.
pub const EACH: u32 = 25;
/// Smaller settlements throw nothing away that anybody would notice.
pub const TOWN: u32 = 30;
/// Half minutes a full house needs to fill its bin.
const BEATS: u32 = 12;
/// What a van carries, and what lies in a yard before the rest goes over the edge.
pub const LOAD: u32 = 20_000;
pub const HEAP: u32 = 40_000;
/// One round of sorting takes this much: one piece of each kind comes out.
pub const ROUND: u32 = 2000;
/// Milliseconds the van stands at a house, and at home.
pub const STOP: u64 = 2000;
/// How long it waits before it looks again for a way that is gone.
const LOOK: u64 = 5000;
/// Kilowatts of a waste power plant.
pub const PLANT: i32 = 60;
/// From this much organic waste in stock on the compost works use it.
pub const COMPOST: i32 = 8;

/// One ride of a van: to a house, or home.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Van {
    pub load: u32,
    /// The house it drives to. Without one it drives home.
    pub to: Option<u16>,
    /// It has no way home. Then it stands on the only field of its route.
    pub stuck: bool,
    /// When it departs, up to `STOP` in the future, and when it is there.
    pub since: u64,
    pub until: u64,
    /// Fields of the way and milliseconds to each. A change of the roads does
    /// not change a ride that has begun.
    pub route: Vec<u16>,
    pub times: Vec<u32>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Waste {
    /// House: what is in its bin.
    pub bins: BTreeMap<u16, u32>,
    /// Waste yard: what has not been sorted yet.
    pub raw: BTreeMap<u16, u32>,
    pub vans: BTreeMap<u16, Van>,
    /// All that was ever thrown away here, what blew away because there was no
    /// room for another heap, what went over the edge and what was sorted.
    pub made: u64,
    pub lost: u64,
    pub over: u64,
    pub sorted: u64,
    /// The houses each van gets to. Not saved.
    area: BTreeMap<u16, Vec<u16>>,
}

/// The fastest ways along the roads from one place.
pub(super) struct Ways {
    /// Milliseconds, the field before, and fields from the start.
    from: Vec<(u32, u16, u16)>,
}

impl Ways {
    /// Milliseconds to a field that can be reached.
    pub(super) fn ms(&self, i: usize) -> Option<u32> {
        Some(self.from[i].0).filter(|ms| *ms < u32::MAX)
    }
    pub(super) fn reached(&self, i: usize) -> bool {
        self.from[i].0 < u32::MAX
    }
}

/// How much fits into the bin of a house of this level.
pub fn bin(level: u8) -> u32 {
    u32::from(beds(level)) * EACH * BEATS
}

impl Van {
    pub(super) fn sound(&self, w: &World) -> bool {
        let steps = |a: u16, b: u16| { let ([x, y], [p, q]) = (place(usize::from(a)), place(usize::from(b))); (x - p).abs() + (y - q).abs() };
        self.load <= LOAD && self.until >= w.now && self.since <= w.now + STOP
            && !self.route.is_empty() && self.route.len() == self.times.len() && self.route.len() <= w.fields.len()
            && self.times[0] == 0 && self.times.windows(2).all(|t| t[0] < t[1])
            && self.route.iter().all(|i| usize::from(*i) < w.fields.len())
            && self.route.windows(2).all(|p| steps(p[0], p[1]) == 1)
            && (!self.stuck || self.route.len() == 1 && self.to.is_none())
            && self.until == self.since + if self.stuck { LOOK } else { u64::from(self.times[self.times.len() - 1]) }
    }
    /// Where its way ends.
    fn end(&self) -> u16 {
        self.route[self.route.len() - 1]
    }
}

impl World {
    /// Milliseconds over a road field.
    fn pace_at(&self, x: i32, y: i32) -> u32 {
        let base = if self.field(x, y).paved { PAVED } else { PACE };
        (if matches!(self.lie(x, y), Lie::Ramp(_)) { base * 3 / 2 } else { base }) as u32
    }
    fn street(&self, i: usize) -> bool {
        let [x, y] = place(i);
        self.fields[i].top.road() && !self.road_closed(x, y)
    }
    /// The road fields from which something can be handed to a building.
    fn doors<'a>(&'a self, b: &'a Building) -> impl Iterator<Item = usize> + 'a {
        b.around().filter(|([x, y], side)| self.touches(*x, *y, side + 2)).map(|([x, y], _)| index(x, y)).filter(|i| self.fields[*i].top.road())
    }
    /// Those of them that are open now.
    pub(super) fn street_doors(&self, b: &Building) -> Vec<usize> {
        self.doors(b).filter(|i| self.street(*i)).collect()
    }
    pub(super) fn ways(&self, starts: &[usize]) -> Ways {
        let mut from = vec![(u32::MAX, 0, 0_u16); self.fields.len()];
        let mut open = BinaryHeap::new();
        for &i in starts {
            from[i] = (0, i as u16, 0);
            open.push(Reverse((0, i)));
        }
        while let Some(Reverse((time, i))) = open.pop() {
            if from[i].0 != time { continue; }
            let steps = from[i].2;
            let mut visit = |k: usize, cost: u32, more: u16| {
                if self.street(k) && time + cost < from[k].0 {
                    from[k] = (time + cost, i as u16, steps.saturating_add(more));
                    open.push(Reverse((time + cost, k)));
                }
            };
            let [x, y] = place(i);
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                if inside(a, b) && self.fields[index(a, b)].building == 0 && self.joins(x, y, side) {
                    visit(index(a, b), self.pace_at(a, b), 1);
                }
            }
            for (k, more) in self.bridges(i) {
                visit(k, u32::from(more) * PACE as u32, more);
            }
        }
        Ways { from }
    }
    /// The door of a building that is reached first.
    pub(super) fn nearest(&self, ways: &Ways, n: u16) -> Option<(u32, usize)> {
        let b = self.building(n)?;
        self.doors(b).map(|i| (ways.from[i].0, i)).filter(|d| d.0 < u32::MAX).min()
    }
    /// The timetable to a field that can be reached.
    pub(super) fn timetable(&self, ways: &Ways, end: usize) -> (Vec<u16>, Vec<u32>) {
        let (mut route, mut times) = (vec![end as u16], vec![ways.from[end].0]);
        let mut at = end;
        while usize::from(ways.from[at].1) != at {
            let back = usize::from(ways.from[at].1);
            let (begin, ride) = (ways.from[back].0, ways.from[at].0 - ways.from[back].0);
            // All that lies between over a link.
            let inner = between(place(at), place(back)).map_or(Vec::new(), |b| b.0);
            let parts = inner.len() as u32 + 1;
            for (j, [x, y]) in inner.into_iter().enumerate() {
                route.push(index(x, y) as u16);
                times.push(begin + ride * (parts - 1 - j as u32) / parts);
            }
            route.push(back as u16);
            times.push(begin);
            at = back;
        }
        route.reverse();
        times.reverse();
        (route, times)
    }

    /// Find out which houses each van gets to.
    pub(super) fn find_rounds(&mut self) {
        let yards: Vec<u16> = self.all().filter(|(_, b)| b.kind == Kind::WasteYard).map(|(n, _)| n).collect();
        let mut area = BTreeMap::new();
        for yard in yards {
            let Some(b) = self.building(yard) else { continue };
            let ways = self.ways(&self.street_doors(b));
            let near = |n: u16| self.nearest(&ways, n).is_some_and(|(_, i)| ways.from[i].2 < FAR);
            area.insert(yard, self.all().filter(|(n, b)| b.kind == Kind::House && near(*n)).map(|(n, _)| n).collect());
        }
        self.waste.area = area;
        let yards: Vec<u16> = self.waste.area.keys().copied().collect();
        yards.into_iter().for_each(|n| self.send_van(n));
    }
    /// The houses a yard looks after.
    pub fn round_of(&self, yard: u16) -> &[u16] {
        self.waste.area.get(&yard).map_or(&[], |a| a)
    }
    /// How full the bin of a house is, in thousandths.
    pub fn bin_fill(&self, house: u16) -> u32 {
        let level = self.building(house).map_or(1, |b| b.level);
        self.waste.bins.get(&house).map_or(0, |n| n * 1000 / bin(level))
    }
    /// Whether a van comes to this house at all.
    pub fn collected(&self, house: u16) -> bool {
        self.waste.area.iter().any(|(n, a)| a.contains(&house) && self.building(*n).is_some_and(|b| b.on))
    }

    /// The people of a house have thrown away what was left of half a minute.
    pub(super) fn discard(&mut self, house: u16) {
        let Some((people, level)) = self.building(house).map(|b| (u32::from(b.people), b.level)) else { return };
        if people == 0 || !self.is_town() { return; }
        let more = people * EACH;
        let there = self.waste.bins.entry(house).or_insert(0);
        let fits = more.min(bin(level).saturating_sub(*there));
        *there += fits;
        self.waste.made += u64::from(more);
        if fits < more { self.spill(house, more - fits); }
        if self.bin_fill(house) * 3 >= 1000 {
            let idle = self.waste.area.iter().find(|(n, a)| !self.waste.vans.contains_key(n) && a.contains(&house)).map(|(n, _)| *n);
            if let Some(yard) = idle { self.send_van(yard); }
        }
    }

    /// Bins of this yard that are at least this full and that no van drives to.
    fn waiting_bins(&self, yard: u16, full: u32) -> impl Iterator<Item = u16> + '_ {
        self.round_of(yard).iter().copied().filter(move |n| self.bin_fill(*n) >= full && !self.waste.vans.values().any(|v| v.to == Some(*n)))
    }

    /// A van that stands at home leaves for the fullest bin.
    pub(super) fn send_van(&mut self, yard: u16) {
        if self.waste.vans.contains_key(&yard) { return; }
        let Some(b) = self.building(yard).filter(|b| b.kind == Kind::WasteYard && b.on) else { return };
        // Before anybody looks for a way.
        if self.waiting_bins(yard, 334).next().is_none() { return; }
        let ways = self.ways(&self.street_doors(b));
        let goal = self.waiting_bins(yard, 334).filter_map(|n| Some((Reverse(self.bin_fill(n)), self.nearest(&ways, n)?, n))).min();
        let Some((_, (_, end), house)) = goal else { return };
        self.depart(yard, 0, Some(house), &ways, end);
    }
    fn depart(&mut self, yard: u16, load: u32, to: Option<u16>, ways: &Ways, end: usize) {
        let (route, times) = self.timetable(ways, end);
        let since = self.now + STOP;
        let until = since + u64::from(times[times.len() - 1]);
        self.waste.vans.insert(yard, Van { load, to, stuck: false, since, until, route, times });
        self.at(until, Event::Van(yard));
    }

    /// A van is where it wanted to go.
    pub(super) fn van(&mut self, yard: u16) {
        let Some(mut van) = self.waste.vans.remove(&yard) else { return };
        let here = usize::from(van.end());
        if let Some(house) = van.to {
            // The house may be gone, or another one stands in its place.
            let there = self.building(house).is_some_and(|b| b.kind == Kind::House && self.doors(b).any(|i| i == here));
            if let Some(rest) = self.waste.bins.get_mut(&house).filter(|_| there) {
                let takes = (*rest).min(LOAD - van.load);
                *rest -= takes;
                van.load += takes;
                self.council.emptied.insert(house, self.now);
            }
        } else if !van.stuck {
            let heap = self.waste.raw.entry(yard).or_insert(0);
            *heap += van.load;
            let over = heap.saturating_sub(HEAP);
            *heap -= over;
            self.waste.over += u64::from(over);
            self.begin(yard);
            self.send_van(yard);
            return;
        }
        let ways = self.ways(&[here]);
        let on = self.building(yard).is_some_and(|b| b.on);
        // Where it gets the most for its time.
        let room = LOAD - van.load;
        let worth = |n: u16, time: u32| u64::from(self.waste.bins[&n].min(room)) * 1_000_000 / (u64::from(time) + STOP);
        let next = if room > 0 && on { self.waiting_bins(yard, 167).filter_map(|n| { let (time, end) = self.nearest(&ways, n)?; Some((Reverse(worth(n, time)), n, end)) }).min() } else { None };
        if let Some((_, house, end)) = next {
            self.depart(yard, van.load, Some(house), &ways, end);
        } else if let Some((_, end)) = self.nearest(&ways, yard) {
            self.depart(yard, van.load, None, &ways, end);
        } else {
            let (since, until) = (self.now, self.now + LOOK);
            self.waste.vans.insert(yard, Van { load: van.load, to: None, stuck: true, since, until, route: vec![here as u16], times: vec![0] });
            self.at(until, Event::Van(yard));
        }
    }

    /// Whether there is enough for a round of sorting.
    pub fn sortable(&self, yard: u16) -> bool {
        self.waste.raw.get(&yard).is_some_and(|n| *n >= ROUND)
    }
    /// A round of sorting has begun.
    pub(super) fn sort_out(&mut self, yard: u16) {
        if let Some(n) = self.waste.raw.get_mut(&yard) {
            *n -= ROUND.min(*n);
            self.waste.sorted += u64::from(ROUND);
        }
    }

    /// So many sorted pieces found no room.
    pub(super) fn tip_over(&mut self, pieces: u16) {
        self.waste.over += 1000 * u64::from(pieces);
        self.waste.sorted = self.waste.sorted.saturating_sub(1000 * u64::from(pieces));
    }

    /// A house or a yard is taken away, and its waste goes over the edge.
    pub(super) fn waste_remove(&mut self, n: u16, b: &Building) {
        let mut over = self.waste.bins.remove(&n).unwrap_or(0) + self.waste.raw.remove(&n).unwrap_or(0);
        if b.kind == Kind::WasteYard && b.work.is_some() {
            over += ROUND;
            self.waste.sorted -= u64::from(ROUND);
        }
        if let Some(van) = self.waste.vans.remove(&n) {
            over += van.load;
            let here = self.here;
            self.calendar.heap.retain(|e| e.0 .2 != here || e.0 .3 != Event::Van(n));
        }
        self.waste.area.remove(&n);
        self.waste.over += u64::from(over);
    }

    /// Which recipe the compost works follow: with enough organic waste the
    /// second one, until nothing is left of it.
    pub(super) fn composts(&self, b: &Building, active: u8) -> u8 {
        let there = self.stock[Good::Organic as usize];
        u8::from(if active == 1 { there > 0 || b.has[0] >= 2 } else { there >= COMPOST })
    }
}
