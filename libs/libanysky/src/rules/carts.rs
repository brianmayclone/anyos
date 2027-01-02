//! Steam carts bring goods between the depot and what lies along the roads.

use alloc::collections::{BinaryHeap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::people::NEEDS;
use super::goods::Good;
use super::island::{index, inside, place};
use super::kinds::{holds, Kind};
use super::land::Lie;
use super::links::{between, Link};
use super::relay::ISLE;
use super::research::Topic;
use super::drones::spec;
use super::time::Event;
use super::world::World;

/// Milliseconds for one field and for loading.
pub const PACE: u64 = 250;
pub const LOADING: u64 = 1000;
/// The same on a road that the steam roller has made flat.
pub const PAVED: u64 = 140;
/// Drones fly this fast, carry so much, and there are so many in a tower.
pub const GLIDE: u64 = 110;
pub const CLAW: u16 = 4;
const SWARM: usize = 4;
/// How far drones fly.
pub const RANGE: i32 = 9;
/// Nobody drives further.
pub const FAR: u16 = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Trip {
    #[default]
    Idle,
    /// To a building, with goods or empty.
    Out,
    Back,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Cart {
    /// Zero on road vehicles. A paid refit is installed at the next landing.
    pub drone_level: u8,
    pub refit: bool,
    pub trip: Trip,
    pub other: u16,
    pub load: Option<(Good, u16)>,
    pub since: u64,
    pub until: u64,
    /// Road fields in driving order. Flights and idle carts have none.
    pub route: Vec<u16>,
    /// First impassable step. The load stays on the cart until the road opens.
    pub waiting: Option<usize>,
}

impl World {
    fn cart_size(&self) -> u16 {
        if self.knows(Topic::BigCarts) { 16 } else { 8 }
    }

    /// How far drones fly from their tower.
    pub fn range(&self) -> i32 {
        self.drone_range(self.drone_level())
    }
    /// What lies around a tower, and the straight way there.
    pub(super) fn find_flights(&mut self, n: u16) {
        let Some(t) = self.building(n) else { return };
        let [cx, cy] = [t.x, t.y];
        let far = self.drone_range(self.tower_level(n));
        let mut reach: Vec<(u16, u16, Vec<[i32; 2]>)> = Vec::new();
        for (k, b) in self.all().filter(|(_, b)| !matches!(b.kind, Kind::Drones | Kind::Depot)) {
            let [w, h] = b.size();
            let at = [b.x + (w - 1) / 2, b.y + (h - 1) / 2];
            let away = (at[0] - cx).abs().max((at[1] - cy).abs());
            if away <= far {
                reach.push((k, away.max(1) as u16, vec![[cx, cy], at]));
            }
        }
        let mut fresh = Vec::new();
        if let Some(b) = self.building_mut(n) {
            b.reach = reach;
            while b.carts.len() < SWARM {
                fresh.push(b.carts.len() as u8);
                b.carts.push(Cart { drone_level: 1, ..Cart::default() });
            }
        }
        for c in fresh {
            self.at(self.now + 200 * u64::from(c), Event::Cart(n, c));
        }
    }

    /// Whether the drones of this tower may start.
    pub fn flies(&self, n: u16) -> bool {
        self.building(n).is_some_and(|b| b.on && b.rate >= 500) && self.storm < 2
    }

    /// Milliseconds for the first `steps` fields of a way, without loading.
    pub(super) fn drive_time(&self, route: &[u16], steps: usize) -> u64 {
        // The way back takes as long as the way there, so a ramp costs half more both ways.
        let slow = |x: i32, y: i32| if matches!(self.lie(x, y), Lie::Ramp(_)) { 3 } else { 2 };
        let on = self.links_of(route);
        let link = |i: usize| on.get(i).copied().flatten();
        let time: u64 = route[..steps].iter().enumerate().map(|(i, p)| match (link(i), place(usize::from(*p))) {
            // Getting on and off counts once.
            (Some(l), _) => l.span.pace().0 + (if i > 0 && link(i - 1) == Some(l) { 0 } else { l.span.pace().1 }),
            (None, [x, y]) => (if self.field(x, y).paved { PAVED } else { PACE }) * slow(x, y) / 2,
        }).sum();
        if self.invented(super::ideas::CARTS) { time * 95 / 100 } else { time }
    }

    /// A repair changes the ways without changing the shape of the island.
    pub(super) fn refresh_traffic(&mut self) {
        self.changed = self.changed.wrapping_add(1);
        self.find_ways();
    }

    /// Search the ways from every depot along the roads.
    pub(super) fn find_ways(&mut self) {
        self.newspaper_roads();
        let many = if self.knows(Topic::ThirdCart) { 3 } else { 2 };
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind == Kind::Drones) {
                self.find_flights(n);
                continue;
            }
            let Some(depot) = self.building(n).filter(|b| b.kind == Kind::Depot) else { continue };
            // The normal range still determines which customers belong to the
            // depot. A temporary diversion may be longer. Keep the old way for
            // an isolated customer so carts can queue and crews can get there.
            let mut reach = self.roads(n, false);
            if reach.iter().any(|r| r.2.iter().any(|&[x, y]| self.road_closed(x, y))) {
                let clear = self.roads(n, true);
                for r in &mut reach {
                    if let Some(other) = clear.iter().find(|o| o.0 == r.0) {
                        r.2.clone_from(&other.2);
                    }
                }
            }
            let active = depot.carts.len();
            let mut fresh = Vec::new();
            if let Some(b) = self.building_mut(n) {
                b.reach = reach;
                while b.carts.len() < many {
                    fresh.push(b.carts.len() as u8);
                    b.carts.push(Cart::default());
                }
            }
            for c in 0..active {
                self.reconsider(n, c);
            }
            for c in fresh {
                self.at(self.now + 200 * u64::from(c), Event::Cart(n, c));
            }
        }
        self.find_rounds();
        self.find_heaps();
        self.find_playground();
        self.tend();
    }

    pub(super) fn roads(&self, n: u16, clear: bool) -> Vec<(u16, u16, Vec<[i32; 2]>)> {
        let Some(depot) = self.building(n) else { return Vec::new() };
        let papers = depot.kind == Kind::Printworks;
        let limit = if clear { u16::MAX } else { FAR };
        let mut from: Vec<Option<(u16, usize)>> = vec![None; self.fields.len()];
        // The nearest first, among equals the one that was seen first.
        let (mut open, mut seen) = (BinaryHeap::new(), 0u32);
        let mut reach: Vec<(u16, u16, Vec<[i32; 2]>)> = Vec::new();
        let passable = |i: usize| {
            let [x, y] = place(i);
            self.fields[i].top.road() && (!clear || !self.road_closed(x, y))
        };
        for ([x, y], side) in depot.around() {
            let i = index(x, y);
            if !self.touches(x, y, side + 2) {
                continue;
            }
            let f = &self.fields[i];
            if passable(i) {
                from[i] = Some((1, i));
                seen += 1;
                open.push(Reverse((1, seen, i)));
            } else if !papers && f.building > 0 && !reach.iter().any(|r| r.0 == f.building - 1) {
                reach.push((f.building - 1, 1, vec![[x, y]]));
            }
        }
        while let Some(Reverse((far, _, i))) = open.pop() {
            if from[i].is_some_and(|f| f.0 < far) {
                continue;
            }
            let [x, y] = place(i);
            for (k, more) in self.bridges(i) {
                let far = far.saturating_add(more);
                if far <= limit && passable(k) && from[k].is_none_or(|f| f.0 > far) {
                    from[k] = Some((far, i));
                    seen += 1;
                    open.push(Reverse((far, seen, k)));
                }
            }
            for side in 0..4 {
                let [nx, ny] = World::neighbour(x, y, side);
                if !inside(nx, ny) {
                    continue;
                }
                let k = index(nx, ny);
                let f = &self.fields[k];
                if !(if f.building > 0 { self.touches(x, y, side) } else { self.joins(x, y, side) }) {
                    continue;
                }
                if f.building > 0 && f.building - 1 != n && !reach.iter().any(|r| r.0 == f.building - 1) {
                    if papers && !self.building(f.building - 1).is_some_and(|b| b.kind == Kind::ReadingBox && b.on) { continue; }
                    let mut way = vec![[x, y]];
                    let mut at = i;
                    while let Some((_, back)) = from[at].filter(|f| f.1 != at) {
                        // Over a link all that lies between.
                        way.extend(between(place(at), place(back)).map_or(Vec::new(), |b| b.0));
                        way.push(place(back));
                        at = back;
                    }
                    way.reverse();
                    reach.push((f.building - 1, far + 1, way));
                } else if far < limit && passable(k) && from[k].is_none_or(|f| f.0 > far + 1) {
                    from[k] = Some((far + 1, i));
                    seen += 1;
                    open.push(Reverse((far + 1, seen, k)));
                }
            }
        }
        if !papers { self.across_fields(&mut reach); }
        reach
    }

    /// Fields side by side need only one road: what the others need is carried
    /// across from where the cart stops.
    fn across_fields(&self, reach: &mut Vec<(u16, u16, Vec<[i32; 2]>)>) {
        let mut i = 0;
        while i < reach.len() {
            if let Some(b) = self.building(reach[i].0).filter(|b| b.kind == Kind::Acre) {
                for ([x, y], _) in b.around() {
                    let Some(next) = self.field(x, y).building.checked_sub(1) else { continue };
                    if self.building(next).is_some_and(|b| b.kind == Kind::Acre) && !reach.iter().any(|r| r.0 == next) {
                        reach.push((next, reach[i].1 + 4, reach[i].2.clone()));
                    }
                }
            }
            i += 1;
        }
    }

    /// Whether a depot can be reached from here, and how far it is.
    pub fn way_to_depot(&self, n: u16) -> Option<u16> {
        self.all().filter(|(_, b)| b.kind == Kind::Depot || (b.kind == Kind::Drones && b.on && b.rate > 0)).flat_map(|(_, b)| &b.reach).filter(|r| r.0 == n).map(|r| r.1).min().or_else(|| self.by_rail(n).then_some(1))
    }

    fn route_to(&self, depot: u16, other: u16) -> Option<Vec<u16>> {
        let way = &self.building(depot)?.reach.iter().find(|r| r.0 == other)?.2;
        Some(way.iter().map(|&[x, y]| index(x, y) as u16).collect())
    }

    /// The link each step of a route lies on.
    fn links_of(&self, route: &[u16]) -> Vec<Option<Link>> {
        if self.links.is_empty() {
            return Vec::new();
        }
        let way: Vec<[i32; 2]> = route.iter().map(|i| place(usize::from(*i))).collect();
        self.on_links(&way)
    }

    /// The first step from `from` on that nobody gets over.
    fn blocked(&self, route: &[u16], from: usize) -> Option<usize> {
        let on = self.links_of(route);
        (from..route.len()).find(|&i| {
            // What lies below a bridge or above a tunnel does not matter.
            if on.get(i).is_some_and(Option::is_some) {
                return false;
            }
            let [x, y] = place(usize::from(route[i]));
            let f = &self.fields[usize::from(route[i])];
            // Neighbouring buildings have a single shared doorstep.
            (!f.top.road() && f.building == 0) || self.road_closed(x, y)
        })
    }

    /// Find a diversion starting where the driver is, even when the nearest
    /// junction lies behind the cart. An acre may share a stop with its peers.
    fn diversion(&self, start: u16, target: u16, stop: u16) -> Option<Vec<u16>> {
        let mut from = vec![u16::MAX; self.fields.len()];
        let mut open = VecDeque::new();
        from[start as usize] = start;
        open.push_back(start);
        while let Some(i) = open.pop_front() {
            let [x, y] = place(i as usize);
            let arrived = i == stop || (0..4).any(|side| {
                let [nx, ny] = World::neighbour(x, y, side);
                inside(nx, ny) && self.touches(x, y, side) && self.fields[index(nx, ny)].building.checked_sub(1) == Some(target)
            });
            if arrived {
                let mut path = Vec::new();
                let mut at = i;
                while at != start {
                    let back = from[at as usize];
                    path.push(at);
                    path.extend(between(place(at as usize), place(back as usize)).map_or(Vec::new(), |b| b.0).iter().map(|&[x, y]| index(x, y) as u16));
                    at = back;
                }
                path.reverse();
                return Some(path);
            }
            let beside = (0..4).filter(|side| self.joins(x, y, *side)).map(|side| World::neighbour(x, y, side));
            let next: Vec<usize> = beside.filter(|[x, y]| inside(*x, *y)).map(|[x, y]| index(x, y)).chain(self.bridges(usize::from(i)).map(|b| b.0)).collect();
            for k in next {
                let [nx, ny] = place(k);
                if self.fields[k].top.road() && from[k] == u16::MAX && !self.road_closed(nx, ny) {
                    from[k] = i;
                    open.push_back(k as u16);
                }
            }
        }
        None
    }

    /// Steps a cart has behind it after so long.
    pub(super) fn steps_done(&self, cart: &Cart, elapsed: u64) -> usize {
        // Count completed steps by the same clock as the delivery event.
        let mut passed = 0;
        let mut end = cart.route.len();
        while passed < end {
            let mid = (passed + end + 1) / 2;
            if LOADING + self.drive_time(&cart.route, mid) <= elapsed {
                passed = mid;
            } else {
                end = mid - 1;
            }
        }
        // Nobody turns on a bridge, only at its far end.
        let on = self.links_of(&cart.route);
        while passed > 0 && passed < cart.route.len() && on.get(passed - 1).is_some_and(Option::is_some) {
            passed += 1;
        }
        passed
    }

    /// A stopped cart has no delivery event. It retains the load, its
    /// reservation at the customer and the length of road already travelled.
    pub(super) fn reconsider(&mut self, n: u16, c: usize) {
        self.reroute(n, c);
        self.give_way(n, c);
    }

    fn reroute(&mut self, n: u16, c: usize) {
        let Some(old) = self.building(n).and_then(|b| b.carts.get(c)) else { return };
        if old.trip == Trip::Idle { return; }
        let removed = old.waiting.is_some() && old.trip == Trip::Out && self.building(old.other).is_none();
        if old.waiting.is_some() && !removed && self.stands_aside(n, c) { return; }
        if !removed && !old.route.is_empty() && old.waiting.is_none() && self.blocked(&old.route, 0).is_none() {
            return;
        }
        let mut cart = old.clone();
        // Saves before roadworks only recorded the destination and time.
        if cart.route.is_empty() {
            let Some(route) = self.route_to(n, cart.other) else { return };
            cart.route = route;
            if cart.trip == Trip::Back { cart.route.reverse(); }
        }
        let mut elapsed = self.now.saturating_sub(cart.since);
        if let Some(step) = cart.waiting {
            let stop = LOADING + self.drive_time(&cart.route, step);
            elapsed = elapsed.min(stop);
            cart.since = self.now - elapsed;
        }
        let mut passed = self.steps_done(&cart, elapsed);
        let on = self.links_of(&cart.route);
        // Where a bridge was taken away below the cart, it goes on from the road before it.
        while passed > 1 && !self.fields[usize::from(cart.route[passed - 1])].top.road() && on.get(passed - 1).is_none_or(Option::is_none) {
            passed -= 1;
        }
        if removed {
            // The reservation went away with the building. Return its load
            // from the last field reached, even if the cart was queuing.
            cart.trip = Trip::Back;
            cart.since = self.now;
            cart.route.truncate(passed);
            cart.route.reverse();
            passed = 0;
        }
        let blocked = self.blocked(&cart.route, passed);
        if !removed && blocked.is_none() && cart.waiting.is_none() {
            if old.route.is_empty() {
                self.building_mut(n).unwrap().carts[c] = cart;
            }
            return;
        }
        cart.waiting = blocked;
        if blocked.is_some() {
            let target = if cart.trip == Trip::Out { cart.other } else { n };
            if passed == 0 {
                if let Some(mut route) = self.route_to(n, cart.other) {
                    if cart.trip == Trip::Back { route.reverse(); }
                    if self.blocked(&route, 0).is_none() {
                        cart.route = route;
                        cart.waiting = None;
                    }
                }
            } else if let Some(path) = self.diversion(cart.route[passed - 1], target, *cart.route.last().unwrap()) {
                cart.route.truncate(passed);
                cart.route.extend(path);
                cart.waiting = None;
            }
        }
        if !removed && old.waiting.is_some() && cart.waiting == old.waiting { return; }
        cart.until = (cart.since + LOADING + self.drive_time(&cart.route, cart.route.len())).max(self.now);
        let event = Event::Cart(n, c as u8);
        if old.waiting.is_none() {
            self.calendar.heap.retain(|e| e.0 .2 != self.here || e.0 .3 != event);
        }
        if cart.waiting.is_none() {
            self.at(cart.until, event);
        }
        self.building_mut(n).unwrap().carts[c] = cart;
    }

    pub(super) fn cart(&mut self, n: u16, c: u8) {
        let Some(slot) = self.building_mut(n).and_then(|b| b.carts.get_mut(c as usize)) else { return };
        if slot.waiting.is_some() { return; }
        let mut cart = core::mem::take(slot);
        let drone = self.building(n).is_some_and(|b| b.kind == Kind::Drones);
        match cart.trip {
            Trip::Out => {
                if cart.other >= ISLE {
                    self.leapt(&mut cart);
                } else {
                    self.drop_off(&mut cart, drone);
                }
                // Reserve the same time for both legs even if the player
                // paves the road during the trip. Only a closure changes it.
                let mut far = cart.until.saturating_sub(cart.since);
                if !drone {
                    cart.route.reverse();
                    // Who had to turn back does not drive all of that again.
                    if let Some(mut route) = self.route_to(n, cart.other).filter(|r| r.len() < cart.route.len() && self.blocked(r, 0).is_none()) {
                        route.reverse();
                        cart.route = route;
                        far = LOADING + self.drive_time(&cart.route, cart.route.len());
                    }
                    cart.waiting = self.blocked(&cart.route, 0);
                    if cart.waiting.is_some() {
                        if let Some(mut route) = self.route_to(n, cart.other).filter(|r| self.blocked(r, 0).is_none()) {
                            route.reverse();
                            cart.route = route;
                            cart.waiting = None;
                        }
                        far = LOADING + self.drive_time(&cart.route, cart.route.len());
                    }
                }
                (cart.trip, cart.since, cart.until) = (Trip::Back, self.now, self.now + far);
            }
            _ => {
                if let Some((good, load)) = cart.load.take() {
                    self.stock[good as usize] += i32::from(load);
                }
                let level = cart.drone_level + u8::from(cart.refit);
                if cart.refit {
                    // The active slot was taken out above. Make its new radius
                    // visible when finding customers for this very departure.
                    self.building_mut(n).unwrap().carts[c as usize].drone_level = level;
                    self.find_flights(n);
                }
                cart = self.next_trip(n, level).unwrap_or(Cart { since: self.now, until: self.now + 1000, ..Cart::default() });
                cart.drone_level = level;
            }
        }
        if let Some(slot) = self.building_mut(n).and_then(|b| b.carts.get_mut(c as usize)) {
            let until = cart.until;
            let waiting = cart.waiting.is_some();
            *slot = cart;
            if !waiting {
                self.at(until, Event::Cart(n, c));
            }
        }
        if !drone {
            self.give_way(n, usize::from(c));
        }
    }

    fn drop_off(&mut self, cart: &mut Cart, drone: bool) {
        let (size, room) = (if drone { spec(cart.drone_level).capacity } else { self.cart_size() }, self.room());
        let stock = self.stock;
        let Some(r) = self.recipe(cart.other) else { return };
        let Some(b) = self.building_mut(cart.other) else { return };
        if let Some((good, load)) = cart.load {
            // Somebody may have replaced the building meanwhile.
            if let Some(i) = r.takes.iter().position(|t| t.0 == good) {
                b.has[i] += load;
                b.coming[i] = b.coming[i].saturating_sub(load);
                cart.load = None;
            }
        }
        if cart.load.is_none() {
            // What the depot has no room for stays, so that it does not keep the cart from the rest.
            let most = (0..r.gives.len()).filter(|&i| b.done[i] > 0 && stock[r.gives[i].0 as usize] < room).max_by_key(|&i| (b.done[i], 9 - i));
            if let Some(i) = most {
                let good = r.gives[i].0;
                let take = i32::from(b.done[i].min(size)).min(room - stock[good as usize]).max(0) as u16;
                b.done[i] -= take;
                cart.load = (take > 0).then_some((good, take));
            }
        }
        self.supplied(cart.other);
    }

    /// The most urgent of all errands, if there is one.
    fn next_trip(&mut self, n: u16, level: u8) -> Option<Cart> {
        let depot = self.building(n)?;
        let drones = depot.kind == Kind::Drones;
        if drones && !self.flies(n) {
            return None;
        }
        if let Some(order) = depot.relay {
            return self.next_leap(order, level);
        }
        let (size, room) = (if drones { spec(level).capacity } else { self.cart_size() }, self.room());
        let mut best: Option<(i32, u16, u16, Option<(Good, u16)>)> = None;
        let radius = self.drone_range(level);
        for (other, far, _) in &depot.reach {
            if drones && i32::from(*far) > radius { continue; }
            let Some(b) = self.building(*other) else { continue };
            let Some(r) = self.recipe(*other) else { continue };
            if b.kind == Kind::TipperShed && !self.filling() { continue; }
            // Others that are already on their way there.
            let busy = depot.carts.iter().filter(|c| c.trip == Trip::Out && c.other == *other && c.load.is_none()).count() as i32;
            let mut offer = |score: i32, load| {
                let score = score - i32::from(*far) * 2;
                if score > 40 && best.is_none_or(|b| score > b.0) {
                    best = Some((score, *other, *far, load));
                }
            };
            for (i, t) in r.takes.iter().enumerate() {
                let full = self.asks(*other, t.0);
                if full == 0 { continue; }
                let kept = NEEDS.iter().position(|k| k.0 == t.0).map_or(0, |k| self.kept[k]);
                let gap = full.saturating_sub(b.has[i] + b.coming[i]);
                let load = i32::from(gap.min(size)).min(self.stock[t.0 as usize] - kept);
                if load > 0 && b.on {
                    offer(1100 * i32::from(gap) / i32::from(full), Some((t.0, load as u16)));
                }
            }
            for (i, t) in r.gives.iter().enumerate() {
                if b.done[i] > 0 && self.stock[t.0 as usize] < room {
                    offer(1000 * i32::from(b.done[i]) / i32::from(holds(b.kind, t.0)) - 1000 * busy, None);
                }
            }
        }
        let (_, other, far, load) = best?;
        let route = if drones { Vec::new() } else { self.route_to(n, other)? };
        let way = if drones {
            u64::from(far) * spec(level).glide * if self.storm > 0 { 2 } else { 1 }
        } else {
            self.drive_time(&route, route.len())
        };
        let waiting = self.blocked(&route, 0);
        if let Some((good, count)) = load {
            self.stock[good as usize] -= i32::from(count);
            let i = self.recipe(other)?.takes.iter().position(|t| t.0 == good)?;
            let b = self.building_mut(other)?;
            b.coming[i] += count;
        }
        Some(Cart { drone_level: level, refit: false, trip: Trip::Out, other, load, since: self.now, until: self.now + LOADING + way, route, waiting })
    }
}
