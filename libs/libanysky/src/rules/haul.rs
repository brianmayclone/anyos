//! The construction yard owns both the excavator and its trucks. Loads belong
//! to the order from departure on. The excavator can use them after unloading.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::carts::{PACE, PAVED};
use super::earth::Task;
use super::goods::Good::{self, *};
use super::island::{index, inside, place, Ground};
use super::land::Lie;
use super::links::between;
use super::reclaim::Fill;
use super::research::Topic;
use super::time::Event;
use super::wide::WIDE;
use super::{Kind, Refused, World};

pub struct Model {
    pub topic: Topic,
    pub name: &'static str,
    /// Steps per minute, at full speed.
    pub steps: u32,
    pub trucks: u8,
    pub capacity: u8,
    pub rise: u8,
    pub depth: u8,
    pub crowns: i64,
    pub goods: &'static [(Good, u16)],
}

static MODELS: [Model; 4] = [
    Model {
        topic: Topic::Reclaim, name: "Dampfbagger", steps: 30,
        trucks: 1, capacity: 8, rise: 2, depth: 2,
        crowns: 0, goods: &[],
    },
    Model {
        topic: Topic::Bucket, name: "Löffelbagger", steps: 45,
        trucks: 2, capacity: 12, rise: 4, depth: 4,
        crowns: 600, goods: &[(Gear, 10), (Tool, 8)],
    },
    Model {
        topic: Topic::Wheel, name: "Schaufelradbagger", steps: 90,
        trucks: 2, capacity: 20, rise: 8, depth: 4,
        crowns: 2400, goods: &[(Gear, 20), (Tube, 12)],
    },
    Model {
        topic: Topic::Walking, name: "Schreitbagger", steps: 150,
        trucks: 2, capacity: 45, rise: 16, depth: 4,
        crowns: 8000, goods: &[(Core, 4), (Hull, 12)],
    },
];

pub fn spec(level: u8) -> &'static Model {
    &MODELS[usize::from(level.clamp(1, 4) - 1)]
}

/// Slowest field of a trip, in milliseconds.
const SLOWEST: u32 = 2000;
/// What a truck drives in addition to stay clear of one field of another.
const DETOUR: u32 = 4000;
/// Time spent tipping the load at the shore, in milliseconds.
pub const UNLOAD: u64 = 1000;
pub const MATERIAL: [Good; 3] = [Stone, Spoil, Soil];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Truck {
    pub yard: u16,
    pub slot: u8,
    /// Stone, spoil, soil. Empty on the way back.
    pub load: [u8; 3],
    pub since: u64,
    /// When the load has been tipped. Then the truck follows its way back.
    pub until: u64,
    /// Fields from the depot to the excavator and milliseconds to each field.
    /// The timetable of an ongoing trip survives a change of roads or depots.
    pub route: Vec<u16>,
    pub times: Vec<u32>,
}

impl Truck {
    pub(super) fn sound(&self, w: &World) -> bool {
        let Some(yard) = w.building(self.yard).filter(|b| b.kind == Kind::Digger) else { return false };
        let m = spec(yard.level);
        let size: u16 = self.load.iter().copied().map(u16::from).sum();
        let ride = u64::from(self.times.last().copied().unwrap_or(0));
        self.slot < m.trucks && size <= u16::from(m.capacity)
            && self.since <= w.now && self.since.checked_add(ride + UNLOAD) == Some(self.until)
            && self.until.checked_add(ride).is_some_and(|end| end > w.now)
            && (size > 0) == (self.until > w.now)
            && self.route.len() == self.times.len() && self.route.len() <= w.fields.len()
            && self.times.first() == Some(&0)
            && self.route.iter().all(|i| usize::from(*i) < w.fields.len())
            && self.times.windows(2).all(|t| t[0] < t[1] && t[1] - t[0] <= SLOWEST)
            && self.route.windows(2).all(|p| {
                let [x, y] = place(usize::from(p[0]));
                let [a, b] = place(usize::from(p[1]));
                (x - a).abs() + (y - b).abs() == 1
            })
    }
}

impl World {
    /// The largest machine actually built on this isle.
    pub fn digger_level(&self) -> u8 {
        self.all().filter(|(_, b)| b.kind == Kind::Digger).map(|(_, b)| b.level).max().unwrap_or(1)
    }

    /// Whether all orders for excavators are beyond a yard of this level.
    pub fn too_small(&self, level: u8) -> bool {
        let mut orders = self.digs.iter().filter(|d| d.task.machine() == Kind::Digger).peekable();
        orders.peek().is_some() && orders.all(|d| matches!(&d.task, Task::Fill(f) if f.required > level))
    }

    pub fn can_upgrade_digger(&self, n: u16) -> Result<(), Refused> {
        let b = self.building(n).filter(|b| b.kind == Kind::Digger && b.level < 4).ok_or(Refused::Nothing)?;
        let m = spec(b.level + 1);
        if !self.knows(m.topic) {
            return Err(Refused::Unknown);
        }
        if self.crowns < m.crowns {
            return Err(Refused::Crowns);
        }
        for &(g, n) in m.goods {
            if self.stock[g as usize] < i32::from(n) {
                return Err(Refused::Missing(g));
            }
        }
        Ok(())
    }

    pub(super) fn upgrade_digger(&mut self, n: u16) -> Result<(), Refused> {
        self.can_upgrade_digger(n)?;
        let b = self.building_mut(n).ok_or(Refused::Nothing)?;
        b.level += 1;
        let m = spec(b.level);
        self.pay(m.crowns, m.goods)?;
        self.changed = self.changed.wrapping_add(1);
        Ok(())
    }
}

impl Fill {
    /// Put the bill on the truck in building order. Never spend material on
    /// the second plot when the first lacks something the depot cannot supply.
    fn pack(&self, capacity: u8, stock: &[i32; super::goods::COUNT]) -> [u8; 3] {
        let mut reserved = self.delivered;
        for truck in &self.trucks {
            for (n, amount) in reserved.iter_mut().zip(truck.load) {
                *n += u16::from(amount);
            }
        }
        let mut load = [0; 3];
        let mut room = capacity;
        for (j, plot) in self.plots.iter().enumerate() {
            let mut spent = if j == 0 { self.spent } else { 0 };
            for (k, (good, count)) in self.bill(plot).into_iter().enumerate() {
                let mut need = count.saturating_sub(spent);
                spent = spent.saturating_sub(count);
                let there = reserved[k].min(u16::from(need));
                reserved[k] -= there;
                need -= there as u8;
                let take = room.min(need).min((stock[good as usize] - i32::from(load[k])).clamp(0, 255) as u8);
                load[k] += take;
                room -= take;
                if take < need || room == 0 {
                    return load;
                }
            }
        }
        load
    }
}

impl World {
    pub fn trucks(&self) -> impl Iterator<Item = &Truck> {
        self.digs.iter().filter_map(|d| match &d.task {
            Task::Fill(f) => Some(f.trucks.iter()),
            _ => None,
        }).flatten()
    }

    /// Whether there is land to be filled.
    pub fn filling(&self) -> bool {
        self.digs.iter().any(|d| matches!(d.task, Task::Fill(_)))
    }

    /// What a truck takes now, and from which shed. The large ones use the
    /// sheds that carts can supply, all others go to the depot.
    fn load_for(&self, fill: &Fill, capacity: u8, wide: bool) -> Option<(Option<u16>, [u8; 3])> {
        let full = |load: [u8; 3]| load.iter().map(|n| u16::from(*n)).sum::<u16>();
        let sheds = self.all().filter(|(n, b)| wide && b.kind == Kind::TipperShed && b.on && self.way_to_depot(*n).is_some());
        let mut any = false;
        let best = sheds.filter_map(|(n, b)| {
            any = true;
            let store = |more: [i32; 3]| {
                let mut all = [0; super::goods::COUNT];
                (0..3).for_each(|k| all[MATERIAL[k] as usize] = i32::from(b.has[k]) + more[k]);
                all
            };
            let load = fill.pack(capacity, &store([0; 3]));
            // It waits for carts on their way, until it is half full.
            let may = fill.pack(capacity, &store(b.coming.map(i32::from)));
            (full(load) > 0 && full(load) * 2 >= full(may)).then_some((n, load))
        }).max_by_key(|(n, load)| (full(*load), Reverse(*n)));
        if any {
            return best.map(|(n, load)| (Some(n), load));
        }
        let load = fill.pack(capacity, &self.stock);
        (load != [0; 3]).then_some((None, load))
    }

    /// Departure is the only point where material leaves the stock or a shed.
    pub(super) fn send_trucks(&mut self) {
        if !self.digs.iter().any(|d| matches!(d.task, Task::Fill(_))) {
            return;
        }
        for yard in 0..self.buildings.len() as u16 {
            let Some(b) = self.building(yard).filter(|b| b.kind == Kind::Digger && b.on && b.rate > 0) else { continue };
            let (m, wide) = (spec(b.level), b.level >= WIDE);
            for slot in 0..m.trucks {
                if self.trucks().any(|t| (t.yard, t.slot) == (yard, slot)) {
                    continue;
                }
                let order = self.digs.iter().enumerate().find_map(|(k, d)| {
                    let Task::Fill(fill) = &d.task else { return None };
                    let (at, _) = self.next_load(fill)?;
                    let (shed, load) = self.load_for(fill, m.capacity, wide)?;
                    let (route, times) = self.clear_way(yard, at, shed)?;
                    Some((k, shed, load, route, times))
                });
                // Another truck may be small enough to pass.
                let Some((k, shed, load, route, times)) = order else { break };
                let until = self.now + u64::from(*times.last().unwrap()) + UNLOAD;
                match shed.and_then(|n| self.building_mut(n)) {
                    Some(b) => b.has.iter_mut().zip(load).for_each(|(n, count)| *n -= u16::from(count)),
                    None => for (good, count) in MATERIAL.into_iter().zip(load) {
                        self.stock[good as usize] -= i32::from(count);
                    },
                }
                if let Task::Fill(fill) = &mut self.digs[k].task {
                    fill.trucks.push(Truck { yard, slot, load, route, times, since: self.now, until });
                }
                self.at(until, Event::Truck(yard, slot));
                if wide {
                    self.all_give_way();
                }
            }
        }
    }

    pub(super) fn truck(&mut self, yard: u16, slot: u8) {
        for dig in &mut self.digs {
            let Task::Fill(fill) = &mut dig.task else { continue };
            let Some(k) = fill.trucks.iter().position(|t| (t.yard, t.slot) == (yard, slot)) else { continue };
            let truck = &mut fill.trucks[k];
            if truck.load != [0; 3] {
                for (there, count) in fill.delivered.iter_mut().zip(core::mem::take(&mut truck.load)) {
                    *there += u16::from(count);
                }
                let home = truck.until + u64::from(*truck.times.last().unwrap());
                self.at(home, Event::Truck(yard, slot));
                self.wake_diggers();
            } else {
                fill.trucks.remove(k);
                self.send_trucks();
            }
            return;
        }
    }

    fn recall_truck(&mut self, truck: &Truck) {
        for (good, count) in MATERIAL.into_iter().zip(truck.load) {
            self.stock[good as usize] += i32::from(count);
        }
        let here = self.here;
        self.calendar.heap.retain(|e| e.0.2 != here || e.0.3 != Event::Truck(truck.yard, truck.slot));
    }

    /// A yard was dismantled or put on a crane. Its slot can be reused.
    pub(super) fn recall_trucks(&mut self, yard: u16) {
        let mut digs = core::mem::take(&mut self.digs);
        for dig in &mut digs {
            if let Task::Fill(fill) = &mut dig.task {
                fill.trucks.retain(|t| {
                    if t.yard != yard { return true; }
                    self.recall_truck(t);
                    false
                });
            }
        }
        self.digs = digs;
    }

    /// When plots disappear, send back just the excess. Keep the remaining
    /// deliveries reserved until the end, even if the order moved in the queue.
    pub(super) fn trim_loads(&mut self, fill: &mut Fill) {
        let mut left = fill.needs().map(|n| n.1);
        for (k, amount) in fill.delivered.iter_mut().enumerate() {
            let keep = u32::from(*amount).min(left[k]);
            self.stock[MATERIAL[k] as usize] += i32::from(*amount) - keep as i32;
            *amount = keep as u16;
            left[k] -= keep;
        }
        fill.trucks.retain_mut(|truck| {
            if fill.plots.is_empty() {
                self.recall_truck(truck);
                return false;
            }
            if truck.load == [0; 3] { return true; }
            for (k, amount) in truck.load.iter_mut().enumerate() {
                let keep = u32::from(*amount).min(left[k]);
                self.stock[MATERIAL[k] as usize] += i32::from(*amount) - keep as i32;
                *amount = keep as u8;
                left[k] -= keep;
            }
            if truck.load != [0; 3] { return true; }
            self.recall_truck(truck);
            false
        });
    }
}

impl World {
    /// Fastest way from any depot to the ground beside the next plot. Only a
    /// shore that is built up all around is reached through the yards there.
    pub(super) fn truck_route(&self, plot: u16, shed: Option<u16>) -> Option<(Vec<u16>, Vec<u32>)> {
        self.route_over(plot, shed, false, &[]).or_else(|| self.route_over(plot, shed, true, &[]))
    }

    /// Whether a load lies ready but no way leads from a depot to its order.
    pub fn cut_off(&self) -> bool {
        self.digs.iter().any(|d| match &d.task {
            Task::Fill(f) if f.trucks.is_empty() && self.waiting_for(f).is_some() && f.pack(1, &self.stock) != [0; 3] => {
                self.next_load(f).is_some_and(|(at, _)| self.truck_route(at, None).is_none())
            }
            _ => false,
        })
    }

    /// Steam trucks can leave the road and cross open country at half speed.
    /// They ford a stream at a quarter of it. `avoid`: roads that
    /// others fill, to be crossed but not followed.
    pub(super) fn route_over(&self, plot: u16, shed: Option<u16>, yards: bool, avoid: &[u16]) -> Option<(Vec<u16>, Vec<u32>)> {
        let [x, y] = place(usize::from(plot));
        let targets = [0, 1, 2, 3].map(|s| {
            let [a, b] = World::neighbour(x, y, s);
            index(a, b)
        });
        let mut previous = vec![(u32::MAX, usize::MAX); self.fields.len()];
        let mut queue = BinaryHeap::new();
        let depot = if self.count(Kind::Depot) > 0 { Kind::Depot } else { Kind::Heart };
        for (_, b) in self.all().filter(|(n, b)| shed.map_or(b.kind == depot, |s| *n == s)) {
            for [a, b] in b.fields() {
                let start = index(a, b);
                previous[start] = (0, start);
                queue.push(Reverse((0, start)));
            }
        }
        while let Some(Reverse((time, i))) = queue.pop() {
            if previous[i].0 != time { continue; }
            if targets.contains(&i) {
                let mut way = vec![i];
                while previous[way[way.len() - 1]].1 != way[way.len() - 1] {
                    way.push(previous[way[way.len() - 1]].1);
                }
                way.reverse();
                // Restore the intermediate fields of bridges and tunnels, and
                // the real times of the fields that were to be avoided.
                let (mut route, mut times) = (vec![way[0] as u16], vec![0]);
                for p in way.windows(2) {
                    let begin = times[times.len() - 1];
                    let extra = if avoid.contains(&(p[1] as u16)) { DETOUR } else { 0 };
                    let ride = previous[p[1]].0 - previous[p[0]].0 - extra;
                    let [[x, y], [a, b]] = [place(p[0]), place(p[1])];
                    let inner = if (a - x).abs() + (b - y).abs() > 1 { between([x, y], [a, b])?.0 } else { Vec::new() };
                    let step = ride / (inner.len() as u32 + 1);
                    for (j, [cx, cy]) in inner.into_iter().enumerate() {
                        route.push(index(cx, cy) as u16);
                        times.push(begin + (j as u32 + 1) * step);
                    }
                    route.push(p[1] as u16);
                    times.push(begin + ride);
                }
                return Some((route, times));
            }
            let mut visit = |k: usize, cost: u32| {
                let cost = if avoid.contains(&(k as u16)) { cost + DETOUR } else { cost };
                if time + cost < previous[k].0 {
                    previous[k] = (time + cost, i);
                    queue.push(Reverse((time + cost, k)));
                }
            };
            let [a, b] = place(i);
            for side in 0..4 {
                let [nx, ny] = World::neighbour(a, b, side);
                if !inside(nx, ny) { continue; }
                let k = index(nx, ny);
                let f = &self.fields[k];
                if f.ground == Ground::Sky || (f.building != 0 && !yards) {
                    continue;
                }
                let pace = if f.building != 0 {
                    u64::from(SLOWEST)
                } else if f.ground == Ground::Water && !f.top.road() {
                    4 * PACE
                } else if f.top.road() && !self.road_closed(nx, ny) {
                    let base = if f.paved { PAVED } else { PACE };
                    if matches!(self.lie(nx, ny), Lie::Ramp(_)) { base * 3 / 2 } else { base }
                } else {
                    2 * PACE
                };
                visit(k, pace as u32);
            }
            for (end, distance) in self.bridges(i) {
                let [nx, ny] = place(end);
                if !self.road_closed(nx, ny) {
                    visit(end, u32::from(distance) * PACE as u32);
                }
            }
        }
        None
    }
}
