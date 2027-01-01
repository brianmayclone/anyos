//! Steam carts bring goods between the depot and what lies along the roads.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::people::NEEDS;
use super::goods::Good;
use super::island::{index, inside, place};
use super::kinds::{holds, wants, Kind};
use super::land::Lie;
use super::links::between;
use super::relay::ISLE;
use super::research::Topic;
use super::space::Mission;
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cart {
    pub trip: Trip,
    pub other: u16,
    pub load: Option<(Good, u16)>,
    pub since: u64,
    pub until: u64,
}

impl World {
    fn cart_size(&self) -> u16 {
        if self.knows(Topic::BigCarts) { 16 } else { 8 }
    }

    /// How far drones fly from their tower.
    pub fn range(&self) -> i32 {
        RANGE + if self.flew(Mission::Satellite) { 5 } else { 0 }
    }
    /// What lies around a tower, and the straight way there.
    fn find_flights(&mut self, n: u16) {
        let Some(t) = self.building(n) else { return };
        let [cx, cy] = [t.x, t.y];
        let far = self.range();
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
                b.carts.push(Cart::default());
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
    /// Milliseconds for a way without loading.
    fn time_for(&self, drones: bool, far: u16, way: &[[i32; 2]]) -> u64 {
        if drones {
            return u64::from(far) * GLIDE * if self.storm > 0 { 2 } else { 1 };
        }
        // The way back takes as long as the way there, so a ramp costs half more both ways.
        let slow = |x: i32, y: i32| if matches!(self.lie(x, y), Lie::Ramp(_)) { 3 } else { 2 };
        let on = if self.links.is_empty() { Vec::new() } else { self.on_links(way) };
        let link = |i: usize| on.get(i).copied().flatten();
        let time: u64 = way.iter().enumerate().map(|(i, p)| match (link(i), *p) {
            // Getting on and off counts once.
            (Some(l), _) => l.span.pace().0 + (if i > 0 && link(i - 1) == Some(l) { 0 } else { l.span.pace().1 }),
            (None, [x, y]) => (if self.field(x, y).paved { PAVED } else { PACE }) * slow(x, y) / 2,
        }).sum();
        if self.invented(super::ideas::CARTS) { time * 95 / 100 } else { time }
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
            let mut from: Vec<Option<(u16, usize)>> = vec![None; self.fields.len()];
            // The nearest first, among equals the one that was seen first.
            let (mut open, mut seen) = (BinaryHeap::new(), 0u32);
            let mut reach: Vec<(u16, u16, Vec<[i32; 2]>)> = Vec::new();
            for ([x, y], side) in depot.around() {
                let i = index(x, y);
                if !self.touches(x, y, side + 2) {
                    continue;
                }
                let f = &self.fields[i];
                if f.top.road() {
                    from[i] = Some((1, i));
                    seen += 1;
                    open.push(Reverse((1, seen, i)));
                } else if f.building > 0 && !reach.iter().any(|r| r.0 == f.building - 1) {
                    reach.push((f.building - 1, 1, vec![[x, y]]));
                }
            }
            while let Some(Reverse((far, _, i))) = open.pop() {
                if from[i].is_some_and(|f| f.0 < far) {
                    continue;
                }
                let [x, y] = place(i);
                for (k, more) in self.bridges(i) {
                    let far = far + more;
                    if far <= FAR && self.fields[k].top.road() && from[k].is_none_or(|f| f.0 > far) {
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
                    } else if f.top.road() && from[k].is_none_or(|f| f.0 > far + 1) && far < FAR {
                        from[k] = Some((far + 1, i));
                        seen += 1;
                        open.push(Reverse((far + 1, seen, k)));
                    }
                }
            }
            self.across_fields(&mut reach);
            let mut fresh = Vec::new();
            if let Some(b) = self.building_mut(n) {
                b.reach = reach;
                while b.carts.len() < many {
                    fresh.push(b.carts.len() as u8);
                    b.carts.push(Cart::default());
                }
            }
            for c in fresh {
                self.at(self.now + 200 * u64::from(c), Event::Cart(n, c));
            }
        }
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

    pub(super) fn cart(&mut self, n: u16, c: u8) {
        let Some(mut cart) = self.building(n).and_then(|b| b.carts.get(c as usize)).copied() else { return };
        let drone = self.building(n).is_some_and(|b| b.kind == Kind::Drones);
        match cart.trip {
            Trip::Out => {
                if cart.other >= ISLE {
                    self.leapt(&mut cart);
                } else {
                    self.drop_off(&mut cart, drone);
                }
                let far = cart.until.saturating_sub(cart.since);
                (cart.trip, cart.since, cart.until) = (Trip::Back, self.now, self.now + far);
            }
            _ => {
                if let Some((good, load)) = cart.load.take() {
                    self.stock[good as usize] += i32::from(load);
                }
                cart = self.next_trip(n).unwrap_or(Cart { since: self.now, until: self.now + 1000, ..Cart::default() });
            }
        }
        if let Some(slot) = self.building_mut(n).and_then(|b| b.carts.get_mut(c as usize)) {
            *slot = cart;
        }
        self.at(cart.until, Event::Cart(n, c));
    }

    fn drop_off(&mut self, cart: &mut Cart, drone: bool) {
        let (size, room) = (if drone { CLAW } else { self.cart_size() }, self.room());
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
    fn next_trip(&mut self, n: u16) -> Option<Cart> {
        let depot = self.building(n)?;
        let drones = depot.kind == Kind::Drones;
        if drones && !self.flies(n) {
            return None;
        }
        if let Some(order) = depot.relay {
            return self.next_leap(order);
        }
        let (size, room) = (if drones { CLAW } else { self.cart_size() }, self.room());
        let mut best: Option<(i32, u16, u16, Option<(Good, u16)>)> = None;
        for (other, far, _) in &depot.reach {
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
        let way = depot.reach.iter().find(|r| r.0 == other).map_or(0, |r| self.time_for(drones, far, &r.2));
        if let Some((good, count)) = load {
            self.stock[good as usize] -= i32::from(count);
            let i = self.recipe(other)?.takes.iter().position(|t| t.0 == good)?;
            let b = self.building_mut(other)?;
            b.coming[i] += count;
        }
        Some(Cart { trip: Trip::Out, other, load, since: self.now, until: self.now + LOADING + way })
    }
}
