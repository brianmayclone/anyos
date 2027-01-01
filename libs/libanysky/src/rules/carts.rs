//! Steam carts bring goods between the depot and what lies along the roads.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use super::people::NEEDS;
use super::goods::Good;
use super::island::{index, inside, place};
use super::kinds::{holds, wants, Kind};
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

    fn drive_time(&self, route: &[u16]) -> u64 {
        let time: u64 = route.iter().map(|i| if self.fields[*i as usize].paved { PAVED } else { PACE }).sum();
        if self.invented(super::ideas::CARTS) { time * 95 / 100 } else { time }
    }

    /// A repair changes the ways without changing the shape of the island.
    pub(super) fn refresh_traffic(&mut self) {
        self.changed = self.changed.wrapping_add(1);
        self.find_ways();
    }

    /// Search the ways from every depot along the roads.
    pub(super) fn find_ways(&mut self) {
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
    }

    fn roads(&self, n: u16, clear: bool) -> Vec<(u16, u16, Vec<[i32; 2]>)> {
        let Some(depot) = self.building(n) else { return Vec::new() };
        let limit = if clear { u16::MAX } else { FAR };
        let mut from: Vec<Option<(u16, usize)>> = vec![None; self.fields.len()];
        let mut open = VecDeque::new();
        let mut reach: Vec<(u16, u16, Vec<[i32; 2]>)> = Vec::new();
        for ([x, y], _) in depot.around() {
            let i = index(x, y);
            let f = &self.fields[i];
            if f.top.road() && (!clear || !self.road_closed(x, y)) {
                from[i] = Some((1, i));
                open.push_back(i);
            } else if f.building > 0 && !reach.iter().any(|r| r.0 == f.building - 1) {
                reach.push((f.building - 1, 1, vec![[x, y]]));
            }
        }
        while let Some(i) = open.pop_front() {
            let far = from[i].map_or(0, |f| f.0);
            let [x, y] = place(i);
            for side in 0..4 {
                let [nx, ny] = World::neighbour(x, y, side);
                if !inside(nx, ny) {
                    continue;
                }
                let k = index(nx, ny);
                let f = &self.fields[k];
                if f.building > 0 && f.building - 1 != n && !reach.iter().any(|r| r.0 == f.building - 1) {
                    let mut way = vec![[x, y]];
                    let mut at = i;
                    while let Some((_, back)) = from[at].filter(|f| f.1 != at) {
                        way.push(place(back));
                        at = back;
                    }
                    way.reverse();
                    reach.push((f.building - 1, far + 1, way));
                } else if f.top.road() && from[k].is_none() && far < limit && (!clear || !self.road_closed(nx, ny)) {
                    from[k] = Some((far + 1, i));
                    open.push_back(k);
                }
            }
        }
        self.across_fields(&mut reach);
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
        self.all().filter(|(_, b)| b.kind == Kind::Depot || (b.on && b.rate > 0)).flat_map(|(_, b)| &b.reach).filter(|r| r.0 == n).map(|r| r.1).min().or_else(|| self.by_rail(n).then_some(1))
    }

    fn route_to(&self, depot: u16, other: u16) -> Option<Vec<u16>> {
        let way = &self.building(depot)?.reach.iter().find(|r| r.0 == other)?.2;
        Some(way.iter().map(|&[x, y]| index(x, y) as u16).collect())
    }

    fn blocked(&self, route: &[u16]) -> Option<usize> {
        route.iter().position(|i| {
            let [x, y] = place(*i as usize);
            let f = &self.fields[*i as usize];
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
            for side in 0..4 {
                let [nx, ny] = World::neighbour(x, y, side);
                if !inside(nx, ny) { continue; }
                let k = index(nx, ny);
                let f = &self.fields[k];
                if i == stop || f.building.checked_sub(1) == Some(target) {
                    let mut path = Vec::new();
                    let mut at = i;
                    while at != start {
                        path.push(at);
                        at = from[at as usize];
                    }
                    path.reverse();
                    return Some(path);
                }
                if f.top.road() && from[k] == u16::MAX && !self.road_closed(nx, ny) {
                    from[k] = i;
                    open.push_back(k as u16);
                }
            }
        }
        None
    }

    /// A stopped cart has no delivery event. It retains the load, its
    /// reservation at the customer and the length of road already travelled.
    fn reconsider(&mut self, n: u16, c: usize) {
        let Some(old) = self.building(n).and_then(|b| b.carts.get(c)) else { return };
        if old.trip == Trip::Idle { return; }
        let removed = old.waiting.is_some() && old.trip == Trip::Out && self.building(old.other).is_none();
        if !removed && !old.route.is_empty() && old.waiting.is_none() && self.blocked(&old.route).is_none() {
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
            let stop = LOADING + self.drive_time(&cart.route[..step]);
            elapsed = elapsed.min(stop);
            cart.since = self.now - elapsed;
        }
        // Count completed steps by the same clock as the delivery event.
        let mut passed = 0;
        let mut end = cart.route.len();
        while passed < end {
            let mid = (passed + end + 1) / 2;
            if LOADING + self.drive_time(&cart.route[..mid]) <= elapsed {
                passed = mid;
            } else {
                end = mid - 1;
            }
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
        let blocked = self.blocked(&cart.route[passed..]).map(|i| passed + i);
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
                    if self.blocked(&route).is_none() {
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
        cart.until = (cart.since + LOADING + self.drive_time(&cart.route)).max(self.now);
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
                    cart.waiting = self.blocked(&cart.route);
                    if cart.waiting.is_some() {
                        if let Some(mut route) = self.route_to(n, cart.other).filter(|r| self.blocked(r).is_none()) {
                            route.reverse();
                            cart.route = route;
                            cart.waiting = None;
                        }
                        far = LOADING + self.drive_time(&cart.route);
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
            let most = (0..r.gives.len()).filter(|&i| b.done[i] > 0).max_by_key(|&i| (b.done[i], 9 - i));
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
            // Others that are already on their way there.
            let busy = depot.carts.iter().filter(|c| c.trip == Trip::Out && c.other == *other && c.load.is_none()).count() as i32;
            let mut offer = |score: i32, load| {
                let score = score - i32::from(*far) * 2;
                if score > 40 && best.is_none_or(|b| score > b.0) {
                    best = Some((score, *other, *far, load));
                }
            };
            for (i, t) in r.takes.iter().enumerate() {
                let full = wants(b.kind, t.0);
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
            self.drive_time(&route)
        };
        let waiting = self.blocked(&route);
        if let Some((good, count)) = load {
            self.stock[good as usize] -= i32::from(count);
            let i = self.recipe(other)?.takes.iter().position(|t| t.0 == good)?;
            let b = self.building_mut(other)?;
            b.coming[i] += count;
        }
        Some(Cart { drone_level: level, refit: false, trip: Trip::Out, other, load, since: self.now, until: self.now + LOADING + way, route, waiting })
    }
}
