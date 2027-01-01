//! The large dump truck takes both lanes of a road. It keeps to its timetable,
//! so everybody else knows when a field is taken. Small vehicles drive around
//! it, turn back to where there is room, or wait: then there is a jam. A second
//! road beside the first one keeps the traffic going.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::carts::{Cart, Trip, LOADING, PACE};
use super::haul::{Truck, UNLOAD};
use super::island::{index, inside, place};
use super::links::between;
use super::time::Event;
use super::{Kind, World};

/// The first yard whose trucks fill a road.
pub const WIDE: u8 = 4;
/// Before and after its middle passes that of a field, its bulk is there.
const BULK: u64 = 600;
/// A driver without any way out looks again after so long.
const PATIENCE: u64 = 1000;
/// Nobody plans further ahead, in steps of the search.
const SEARCH: usize = 20_000;

/// When which field is taken, each list in order and without overlaps.
pub(super) type Taken = BTreeMap<u16, Vec<(u64, u64)>>;

/// Times a truck is in the middle of each field of its way, there and back.
fn passes(route: &[u16], times: &[u32], until: u64) -> Vec<(u16, [u64; 2])> {
    let ride = u64::from(times.last().copied().unwrap_or(0));
    let begin = (until - UNLOAD).saturating_sub(ride);
    route.iter().zip(times).map(|(at, t)| (*at, [begin + u64::from(*t), until + ride - u64::from(*t)])).collect()
}

/// A way for a cart, and where it waits first: fields driven and until when.
struct Plan {
    path: Vec<u16>,
    wait: Option<(usize, u64)>,
}

impl World {
    pub fn is_wide(&self, t: &Truck) -> bool {
        self.building(t.yard).is_some_and(|b| b.level >= WIDE)
    }

    /// The road fields that trucks will still take.
    fn taken(&self, all: bool) -> Taken {
        let mut taken = Taken::new();
        for t in self.trucks().filter(|t| all || self.is_wide(t)) {
            for (at, both) in passes(&t.route, &t.times, t.until) {
                if !self.fields[usize::from(at)].top.road() {
                    continue;
                }
                taken.entry(at).or_default().extend(both.map(|m| (m.saturating_sub(BULK), m + BULK)).into_iter().filter(|w| w.1 > self.now));
            }
        }
        for list in taken.values_mut() {
            list.sort_unstable();
            let mut whole: Vec<(u64, u64)> = Vec::new();
            for w in list.drain(..) {
                match whole.last_mut() {
                    Some(last) if w.0 <= last.1 => last.1 = last.1.max(w.1),
                    _ => whole.push(w),
                }
            }
            *list = whole;
        }
        taken.retain(|_, list| !list.is_empty());
        taken
    }

    /// A way for a truck of this yard that leaves now and meets no other where
    /// one of them fills the road. `None`: it has to wait for the others.
    pub(super) fn clear_way(&self, yard: u16, plot: u16, shed: Option<u16>) -> Option<(Vec<u16>, Vec<u32>)> {
        let (route, times) = self.truck_route(plot, shed)?;
        let taken = self.taken(self.building(yard)?.level >= WIDE);
        let ride = |times: &[u32]| u64::from(times.last().copied().unwrap_or(0));
        let meets = |route: &[u16], times: &[u32]| passes(route, times, self.now + ride(times) + UNLOAD).into_iter()
            .any(|(at, both)| taken.get(&at).is_some_and(|l| l.iter().any(|w| both.iter().any(|t| w.0 < t + PACE / 2 && t.saturating_sub(PACE / 2) < w.1))));
        if taken.is_empty() || !meets(&route, &times) {
            return Some((route, times));
        }
        // Beside the others, if that is sooner than after them.
        let after = taken.values().flatten().map(|w| w.1).max().unwrap_or(self.now) - self.now;
        let avoid: Vec<u16> = taken.keys().copied().collect();
        self.route_over(plot, shed, false, &avoid).filter(|(r, t)| 2 * ride(t) <= 2 * ride(&times) + after && !meets(r, t))
    }

    /// A large truck has left. Who is on the road makes room.
    pub(super) fn all_give_way(&mut self) {
        for n in 0..self.buildings.len() as u16 {
            let carts = self.building(n).filter(|b| b.kind == Kind::Depot).map_or(0, |b| b.carts.len());
            (0..carts).for_each(|c| self.give_way(n, c));
        }
    }

    /// Whether this cart stands because of a large truck, and will go on.
    pub(super) fn stands_aside(&self, n: u16, c: usize) -> bool {
        self.calendar.heap.iter().any(|e| e.0 .2 == self.here && e.0 .3 == Event::Way(n, c as u8))
    }

    /// If this cart would meet a large truck, find it a better way.
    pub(super) fn give_way(&mut self, n: u16, c: usize) {
        if !self.trucks().any(|t| self.is_wide(t)) {
            return;
        }
        let Some(cart) = self.building(n).and_then(|b| b.carts.get(c)) else { return };
        if cart.trip == Trip::Idle || cart.waiting.is_some() || cart.route.is_empty() {
            return;
        }
        let taken = self.taken(false);
        let passed = self.passed(cart);
        let at = |i: usize| cart.since + LOADING + self.drive_time(&cart.route, i);
        let meets = (passed..cart.route.len()).any(|i| taken.get(&cart.route[i]).is_some_and(|l| {
            let (a, b) = (at(i), at(i + 1));
            l.iter().any(|w| w.0 < b && a < w.1)
        }));
        if !meets {
            return;
        }
        let mut cart = cart.clone();
        let (home, target) = if cart.trip == Trip::Out { (n, cart.other) } else { (cart.other, n) };
        let stop = cart.route[cart.route.len() - 1];
        let start = passed.checked_sub(1).map(|i| cart.route[i]);
        let begin = at(passed).max(self.now);
        let wake = match self.way_around(&taken, home, start, begin, target, stop) {
            Some(plan) => {
                cart.route.truncate(passed);
                cart.route.extend(plan.path);
                cart.waiting = plan.wait.map(|w| passed + w.0);
                plan.wait.map(|w| w.1)
            }
            None => {
                cart.waiting = Some(passed);
                Some(begin + PATIENCE)
            }
        };
        cart.until = cart.since + LOADING + self.drive_time(&cart.route, cart.route.len());
        let event = Event::Cart(n, c as u8);
        self.calendar.heap.retain(|e| e.0 .2 != self.here || e.0 .3 != event);
        match wake {
            Some(t) => self.at(t.max(self.now + 1), Event::Way(n, c as u8)),
            None => self.at(cart.until.max(self.now), event),
        }
        if let Some(slot) = self.building_mut(n).and_then(|b| b.carts.get_mut(c)) {
            *slot = cart;
        }
    }

    /// The earliest arrival among all ways and all places to wait. `start` is
    /// the field the cart has reached at `begin`, or it stands at `home`.
    fn way_around(&self, taken: &Taken, home: u16, start: Option<u16>, begin: u64, target: u16, stop: u16) -> Option<Plan> {
        /// A field in one of the times between two trucks.
        struct Seen { at: u16, came: u64, left: u64, free: u64, from: usize }
        let mut seen: Vec<Seen> = Vec::new();
        let mut best: BTreeMap<(u16, u64), u64> = BTreeMap::new();
        let mut open = BinaryHeap::new();
        // Times between two trucks at a field, from `t` on.
        let gaps = |at: u16| {
            let list = taken.get(&at).map_or(&[][..], |l| &l[..]);
            (0..=list.len()).map(move |i| (if i == 0 { 0 } else { list[i - 1].1 }, list.get(i).map_or(u64::MAX, |w| w.0)))
        };
        let cost = |at: u16| self.drive_time(&[at], 1);
        let usable = |at: u16| {
            let [x, y] = place(usize::from(at));
            self.fields[usize::from(at)].top.road() && !self.road_closed(x, y)
        };
        let mut next: Vec<(u16, u64)> = Vec::new();
        // The first ones: what lies at the door, or the field it is on.
        match start {
            Some(at) => {
                let free = gaps(at).find(|g| g.0 <= begin && begin < g.1).map_or(begin + 2 * PACE, |g| g.1);
                seen.push(Seen { at, came: begin, left: begin, free, from: usize::MAX });
                open.push(Reverse((begin, 0)));
            }
            None => {
                let b = self.building(home)?;
                for ([x, y], side) in b.around() {
                    let at = index(x, y) as u16;
                    if !usable(at) || !self.touches(x, y, side + 2) { continue; }
                    for (from, free) in gaps(at) {
                        let left = begin.max(from);
                        let came = left + cost(at);
                        if came <= free && best.get(&(at, free)).is_none_or(|t| *t > came) {
                            best.insert((at, free), came);
                            open.push(Reverse((came, seen.len())));
                            seen.push(Seen { at, came, left, free, from: usize::MAX });
                        }
                    }
                }
            }
        }
        while let Some(Reverse((came, k))) = open.pop() {
            let (at, free) = (seen[k].at, seen[k].free);
            if best.get(&(at, free)).is_some_and(|t| *t < came) { continue; }
            let [x, y] = place(usize::from(at));
            let arrived = (start.is_none() || k > 0) && (at == stop || (0..4).any(|side| {
                let [a, b] = World::neighbour(x, y, side);
                inside(a, b) && self.touches(x, y, side) && self.fields[index(a, b)].building.checked_sub(1) == Some(target)
            }));
            if arrived {
                let mut way = Vec::new();
                let mut i = k;
                while i != usize::MAX {
                    way.push(i);
                    i = seen[i].from;
                }
                way.reverse();
                let mut plan = Plan { path: Vec::new(), wait: None };
                let mut clock = begin;
                for (j, &i) in way.iter().enumerate() {
                    let s = &seen[i];
                    if j == 0 && start.is_some() { continue; }
                    if s.left > clock && plan.wait.is_none() {
                        plan.wait = Some((plan.path.len(), s.left));
                    }
                    if let Some(back) = j.checked_sub(1).map(|j| seen[way[j]].at) {
                        let inner = between(place(usize::from(back)), place(usize::from(s.at))).map_or(Vec::new(), |b| b.0);
                        plan.path.extend(inner.iter().map(|&[x, y]| index(x, y) as u16));
                    }
                    plan.path.push(s.at);
                    clock = s.came;
                }
                return Some(plan);
            }
            if seen.len() > SEARCH { return None; }
            next.clear();
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                if inside(a, b) && self.joins(x, y, side) {
                    let to = index(a, b) as u16;
                    next.push((to, 0));
                }
            }
            next.extend(self.bridges(usize::from(at)).map(|(to, more)| (to as u16, u64::from(more) * PACE)));
            for &(to, ride) in &next {
                if !usable(to) { continue; }
                let ride = if ride > 0 { ride } else { cost(to) };
                for (from, until) in gaps(to) {
                    let left = came.max(from);
                    let there = left + ride;
                    // It has to be gone before a truck comes here, and across
                    // before one comes there.
                    if left > free || there > until || best.get(&(to, until)).is_some_and(|t| *t <= there) { continue; }
                    best.insert((to, until), there);
                    open.push(Reverse((there, seen.len())));
                    seen.push(Seen { at: to, came: there, left, free: until, from: k });
                }
            }
        }
        None
    }

    /// Steps this cart has behind it by the clock. Nobody turns on a bridge.
    fn passed(&self, cart: &Cart) -> usize {
        let elapsed = self.now.saturating_sub(cart.since);
        self.steps_done(cart, elapsed)
    }
}
