//! Steam and current. Every connected net shares what its sources give. Steam
//! loses a little with every pipe but no storm can stop it, current is the
//! other way round.

use alloc::vec;
use alloc::vec::Vec;

mod grid;

pub use grid::{connected, reach};
pub(crate) use grid::{wire_height, HIGHEST, SAG};
use grid::{Grid, Posts};
use super::island::{self, index, inside, place, CABLE, LEGACY, PIPE, PYLON, SIDE, STATION, VOLTAGE};
use super::kinds::Kind;
use super::research::Topic;
use super::water;
use super::world::{Building, World};

/// Maximum straight-line distance between two high-voltage towers, in fields.
pub const SPAN: i32 = reach(island::HIGH);

pub const BOILER: i32 = 100;
/// What an electric boiler makes of its 100 kW.
pub const ELECTRIC: i32 = 80;
pub const TURBINE: i32 = 60;
pub const FUSION: i32 = 1000;
/// A water wheel beside a calm stream, and more for every step of a fall.
pub const WHEEL: i32 = 50;
pub const FALL: i32 = 25;
/// What a computer gives to the pipes at its walls.
pub const WARMTH: i32 = 15;
/// Pipes that lose one kilowatt together.
const LOSS: i32 = 4;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Net {
    pub power: bool,
    pub members: Vec<u16>,
    pub lines: i32,
    /// Sections are addressed by a field, never by the transient net index.
    pub sections: Vec<u16>,
    /// Electrical losses in kW along overhead spans and through windings.
    pub loss: i32,
    grid: Grid,
    posts: Posts,
    pub supply: i32,
    pub demand: i32,
    /// What everybody gets of what they need, in thousandths.
    pub share: u16,
    /// What flows into the stores of the net, or out of them below zero.
    pub flow: i32,
}

/// Kilojoules a store holds and the most it gives or takes at once.
pub fn store(b: &Building) -> Option<(u32, i32)> {
    match b.kind {
        Kind::Screw => Some((u32::from(b.pool) * water::DEEP, water::SCREW)),
        Kind::SteamTank => Some((8000, 100)),
        Kind::Battery => Some((6000, 100)),
        _ => None,
    }
}
/// Seconds between two looks at the stores.
const BEAT: i32 = 5;

impl World {
    /// Overhead wires leaving a mast, also used for the building preview.
    /// Skip a wire when a third mast offers two strictly shorter spans. Each
    /// skipped span thus still has a path, even after taking out other wires.
    /// No wire goes through a hill.
    pub fn spans(&self, x: i32, y: i32) -> impl Iterator<Item = [i32; 2]> + '_ {
        self.spans_at(x, y, self.field(x, y).above & (VOLTAGE | LEGACY))
    }

    /// Preview the spans of a mast of the selected grade at an empty field.
    pub fn spans_at(&self, x: i32, y: i32, voltage: u8) -> impl Iterator<Item = [i32; 2]> + '_ {
        let span = reach(voltage);
        let mut near = Vec::new();
        for b in y.saturating_sub(span).max(0)..=y.saturating_add(span).min(SIDE - 1) {
            for a in x.saturating_sub(span).max(0)..=x.saturating_add(span).min(SIDE - 1) {
                if self.fields[index(a, b)].above & (PYLON | VOLTAGE | LEGACY) != PYLON | voltage { continue; }
                let d = (x - a) * (x - a) + (y - b) * (y - b);
                if d > 0 && d <= span * span && self.in_sight([x, y], [a, b], voltage) {
                    near.push((d, [a, b]));
                }
            }
        }
        near.sort_unstable_by_key(|&(d, _)| d);
        (0..near.len()).filter_map(move |i| {
            let (d, [a, b]) = near[i];
            for &(dist, [u, v]) in &near[..i] {
                if dist == d { break; }
                if (a - u) * (a - u) + (b - v) * (b - v) < d && self.in_sight([a, b], [u, v], voltage) {
                    return None;
                }
            }
            Some([a, b])
        })
    }

    pub(super) fn find_nets(&mut self) {
        self.nets.clear();
        let mut posts = Posts::default();
        let mut enabled = vec![true; self.fields.len()];
        let mut substations = false;
        for power in [false, true] {
            let line = if power { CABLE } else { PIPE };
            if power {
                for (i, f) in self.fields.iter().enumerate() {
                    enabled[i] = posts.check(self, f.above);
                    substations |= f.above & STATION != 0;
                }
            }
            let mut seen = vec![false; self.fields.len()];
            let mut taken = vec![false; self.buildings.len()];
            let mut regions = vec![usize::MAX; self.fields.len()];
            for start in 0..self.fields.len() {
                if seen[start] || self.fields[start].above & line == 0 {
                    continue;
                }
                let mut net = Net { power, ..Net::default() };
                let mut open = vec![start];
                seen[start] = true;
                let mut sections = alloc::collections::BTreeMap::new();
                while let Some(i) = open.pop() {
                    net.lines += 1;
                    let [x, y] = place(i);
                    let wire = self.fields[i].above;
                    let live = !power || enabled[i];
                    if power && live && wire & STATION != 0 {
                        net.grid.transformer(i);
                    }
                    if power && live && wire & PYLON != 0 {
                        for [a, b] in self.spans(x, y) {
                            let k = index(a, b);
                            if !enabled[k] { continue; }
                            if substations && i < k && (x - a).abs() + (y - b).abs() > 1 {
                                let length = crate::math::sqrt(((x - a) * (x - a) + (y - b) * (y - b)) as f32);
                                net.grid.wire(i, wire, k, self.fields[k].above, length);
                            }
                            if !seen[k] {
                                seen[k] = true;
                                open.push(k);
                            }
                        }
                    }
                    let section = self.section_anchor(i, line, &mut regions);
                    let old = sections.entry(section).or_insert(i);
                    if self.prefer_anchor(i, *old, power) { *old = i; }
                    if !live { continue; }
                    for side in 0..4 {
                        let [nx, ny] = World::neighbour(x, y, side);
                        if !inside(nx, ny) {
                            continue;
                        }
                        let k = index(nx, ny);
                        let f = self.fields[k];
                        if f.above & line != 0 && (!power || enabled[k] && connected(wire, f.above)) {
                            if power && substations && i < k {
                                net.grid.wire(i, wire, k, f.above, 1.0);
                            }
                            if !seen[k] {
                                seen[k] = true;
                                open.push(k);
                            }
                        }
                        if power && wire & (STATION | VOLTAGE) != 0 { continue; }
                        let n = f.building.wrapping_sub(1);
                        let Some(b) = self.building(n).filter(|b| f.building > 0 && b.kind.joins(power) && !taken[n as usize]) else { continue };
                        taken[n as usize] = true;
                        net.members.push(n);
                        // A machine passes on what its other sides touch.
                        for ([ax, ay], _) in b.around() {
                            let a = index(ax, ay);
                            let other = self.fields[a].above;
                            if other & line == 0 || power && (!enabled[a] || other & (STATION | VOLTAGE) != 0) {
                                continue;
                            }
                            if power && substations { net.grid.attach(a, n); }
                            if !seen[a] {
                                seen[a] = true;
                                open.push(a);
                            }
                        }
                    }
                }
                net.sections = sections.values().map(|&i| super::maintenance::line_id(i, power)).collect();
                net.grid.prepare(self, &net.members);
                net.members.sort_unstable();
                self.nets.push(net);
            }
        }
        // Cache the island-wide vacancy snapshot with its derived topology,
        // so that it also travels with the nets when visiting another island.
        if let Some(first) = self.nets.first_mut() {
            first.posts = posts;
        }
    }

    pub fn net_of(&self, n: u16, power: bool) -> Option<&Net> {
        self.nets.iter().find(|t| t.power == power && t.members.binary_search(&n).is_ok())
    }

    /// The power net of a mast or substation on this field.
    pub fn grid_at(&self, x: i32, y: i32) -> Option<&Net> {
        let id = super::maintenance::line_id(index(x, y), true);
        self.nets.iter().find(|t| t.power && t.sections.contains(&id))
    }

    /// Fill gaps from the stores of a net, or fill them with what is left.
    fn balance(&self, net: &mut Net) {
        let (mut gives, mut takes) = (0, 0);
        for b in net.members.iter().filter_map(|n| self.building(*n)) {
            let Some((most, limit)) = store(b) else { continue };
            gives += limit.min(b.charge as i32 / BEAT);
            takes += limit.min((most - b.charge) as i32 / BEAT);
        }
        net.flow = if net.demand > net.supply { -gives.min(net.demand - net.supply) } else { takes.min(net.supply - net.demand) };
        // Discharging a battery also sends energy across the damaged line.
        let percent = self.line_efficiency(net);
        if net.flow < 0 {
            let missing = net.demand - net.supply;
            net.flow = -gives.min((missing * 100 + percent - 1) / percent);
            net.supply += -net.flow * percent / 100;
        }
    }
    /// Five seconds have passed for the stores.
    pub(super) fn fill_stores(&mut self) {
        for k in 0..self.nets.len() {
            if self.nets[k].grid.transformed() {
                for j in 0..self.nets[k].grid.flows.len() {
                    let (n, kw) = self.nets[k].grid.flows[j];
                    if let Some(b) = self.building_mut(n) {
                        b.charge = (b.charge as i32 + kw * BEAT) as u32;
                    }
                }
                continue;
            }
            let mut left = self.nets[k].flow * BEAT;
            for i in 0..self.nets[k].members.len() {
                let n = self.nets[k].members[i];
                let Some(b) = self.building_mut(n) else { continue };
                let Some((most, limit)) = store(b) else { continue };
                let step = left.clamp(-(b.charge as i32).min(limit * BEAT), ((most - b.charge) as i32).min(limit * BEAT));
                b.charge = (b.charge as i32 + step) as u32;
                left -= step;
            }
        }
    }

    /// Kilowatts of steam a boiler can give now.
    pub(super) fn heat(&self, b: &Building) -> i32 {
        match b.kind {
            Kind::Boiler if b.work.is_some() => BOILER,
            Kind::ElectricBoiler if b.on && b.work.is_some() => ELECTRIC * i32::from(b.rate.min(1000)) / 1000,
            _ => 0,
        }
    }

    /// Share steam and current anew and set the speed of every machine.
    pub(super) fn share_energy(&mut self) {
        if self.nets.first().is_some_and(|net| net.posts.changed(self)) {
            self.find_nets();
            self.maintenance_lines();
        }
        // Electric boilers carry what happens in one net into the other. With
        // a turbine behind them less than half comes back, so this ends soon.
        for _ in 0..16 {
            if !self.share_once() {
                break;
            }
        }
    }
    /// Returns whether a change in generator output requires another pass.
    fn share_once(&mut self) -> bool {
        let heating: Vec<u16> = self.all().filter(|(n, b)| b.kind == Kind::ElectricBoiler && b.on && b.work.is_some() && self.wanted(*n)).map(|(n, _)| n).collect();
        let rests = |n: u16, b: &Building| b.kind == Kind::ElectricBoiler && !heating.contains(&n);
        let mut nets = core::mem::take(&mut self.nets);
        let need = |w: &World, net: &Net| -> i32 { net.members.iter().filter_map(|&n| Some((n, w.building(n)?))).filter(|(n, b)| b.on && !rests(*n, b)).map(|(_, b)| w.demand(b, net.power)).sum() };
        for net in nets.iter_mut() {
            net.demand = need(self, net);
        }
        let mut idle = Vec::new();
        for net in nets.iter().filter(|t| t.power && t.demand == 0) {
            idle.extend(net.members.iter().copied().filter(|&n| self.building(n).is_some_and(|b| b.kind == Kind::Turbine)));
        }
        for net in nets.iter_mut().filter(|t| !t.power) {
            let resting = net.members.iter().filter(|n| idle.contains(n) && self.building(**n).is_some_and(|b| b.on)).count() as i32;
            net.demand -= resting * Kind::Turbine.spec().steam;
            let hot: i32 = net.members.iter().filter_map(|&n| {
                let b = self.building(n)?;
                let percent = if b.kind == Kind::Boiler { self.efficiency(n) } else { 100 };
                Some(self.heat(b) * percent / 100)
            }).sum();
            // From what they did a moment ago: their current is shared later.
            let warm: i32 = net.members.iter().filter_map(|n| self.building(*n)).filter(|b| b.kind == Kind::Computer && b.on).map(|b| WARMTH * i32::from(b.rate) / 1000).sum();
            net.supply = (hot + warm - net.lines / LOSS).max(0) * self.line_efficiency(net) / 100;
            self.balance(net);
            net.share = share(net.supply, net.demand);
        }
        let hands = self.hands;
        let level = |b: &Building| i32::from(if b.kind.spec().workers == 0 { 1000 } else { hands[usize::from(b.kind.spec().crew)] });
        let steam_for = |nets: &[Net], n: u16| nets.iter().find(|t| !t.power && t.members.binary_search(&n).is_ok()).map_or(0, |t| i32::from(t.share));
        let mut rates: Vec<(u16, u16)> = Vec::new();
        let (wind, sun) = (self.wind(), self.sun());
        let mind = { let (gives, asks) = self.thinking(); share(gives, asks) };
        let left = match self.storm {
            3 if self.knows(Topic::Shield) => 500,
            3 => 0,
            _ => 1000,
        };
        for k in 0..nets.len() {
            if !nets[k].power {
                continue;
            }
            let mut supply = 0;
            let mut generators = Vec::new();
            let mut loads = Vec::new();
            let transmitted = nets[k].grid.transformed();
            for &n in &nets[k].members {
                let Some(b) = self.building(n).filter(|b| b.on) else { continue };
                if transmitted {
                    let need = self.demand(b, true);
                    if need > 0 && !rests(n, b) { loads.push((n, need)); }
                }
                let gives = match b.kind {
                    Kind::Turbine if nets[k].demand > 0 => TURBINE * steam_for(&nets, n) / 1000,
                    Kind::Wind => wind * self.breeze(b) / 100 * self.efficiency(n) / 100,
                    Kind::Solar => 40 * sun / 1000,
                    Kind::WaterWheel => (WHEEL + FALL * i32::from(b.fall)).min(self.turned(n)),
                    Kind::Fusion if b.work.is_some() => {
                        let output = FUSION * level(b) / 1000 * i32::from(mind) / 1000;
                        supply += output;
                        if transmitted && output > 0 { generators.push((n, output)); }
                        continue;
                    }
                    Kind::WastePlant if b.work.is_some() => {
                        // As much as it burns.
                        let output = super::waste::PLANT * level(b) / 1000 * self.efficiency(n) / 100;
                        supply += output;
                        if transmitted && output > 0 { generators.push((n, output)); }
                        continue;
                    }
                    _ => continue,
                };
                let gives = gives * level(b) / 1000;
                supply += gives;
                if transmitted && gives > 0 { generators.push((n, gives)); }
                rates.push((n, (gives * 1000 / 60).clamp(0, 1000) as u16));
            }
            let net = &mut nets[k];
            let gross = supply * left / 1000 * self.line_efficiency(net) / 100;
            if transmitted && left > 0 {
                net.transmit(self, &generators, &loads, gross);
            } else {
                net.supply = gross;
                net.loss = 0;
                net.flow = 0;
                net.grid.flows.clear();
                if left > 0 { self.balance(net); }
            }
            net.share = share(net.supply, net.demand);
        }
        for (n, b) in self.all() {
            if b.kind.dynamo() {
                if !rates.iter().any(|r| r.0 == n) {
                    rates.push((n, 0));
                }
                continue;
            }
            let mut rate = if b.on && !rests(n, b) { level(b) } else { 0 };
            for power in [false, true] {
                if self.demand(b, power) > 0 {
                    let share = nets.iter().find(|t| t.power == power && t.members.binary_search(&n).is_ok()).map_or(0, |t| i32::from(t.share));
                    rate = rate * share / 1000;
                    if power && self.storm == 2 {
                        let shield = self.design_of(b).map_or(0, |d| d.shield());
                        rate = rate * (100 + shield) / 200;
                    }
                }
            }
            rate = rate * self.site.bonus(b.kind) / 1000 * self.refined(b.kind) / 1000;
            if let Some(d) = self.design_of(b) {
                rate = rate * d.speed() / 100;
            }
            if b.kind == Kind::Acre {
                rate = rate * i32::from(self.crop_speed(n)) / 1000;
            }
            if b.kind.spec().recipe.is_some() && !matches!(b.kind, Kind::Boiler | Kind::Observatory) {
                rate = rate * self.efficiency(n) / 100;
            }
            if b.kind == Kind::Acre && !self.tended(n) {
                rate = 0;
            }
            if b.kind == Kind::BeamPump && !self.drilled(b) {
                rate = 0;
            }
            if b.kind == Kind::Pump {
                rate = rate * i32::from(self.granted(n)) / 1000;
            }
            if b.kind == Kind::SynthHall {
                rate = rate * i32::from(mind) / 1000;
            }
            // Nine tenths of the normal duration, including work in progress.
            if self.trained(n) { rate = (rate * 10 + 8) / 9; }
            rates.push((n, rate as u16));
        }
        self.nets = nets;
        self.thinks = [0; 2];
        for (n, rate) in &rates {
            match self.building(*n).filter(|b| b.on).map(|b| b.kind) {
                Some(Kind::Computer) => self.thinks[0] += 10 * i32::from(*rate) / 1000,
                Some(Kind::SynthHall) => self.thinks[1] += 5,
                Some(Kind::Fusion) => self.thinks[1] += 10,
                _ => {}
            }
        }
        let mut again = false;
        let wells = rates.iter().any(|(n, rate)| self.building(*n).is_some_and(|b| b.kind == Kind::BeamPump && b.rate != *rate));
        for (n, rate) in rates {
            again |= self.building(n).is_some_and(|b| b.kind == Kind::ElectricBoiler && b.work.is_some() && b.rate != rate);
            if self.building(n).is_some_and(|b| b.rate != rate || b.work.is_some_and(|w| w.rate != rate)) {
                again |= self.set_rate(n, rate);
            }
        }
        if wells {
            self.share_water();
            again = true;
        }
        // Fires that somebody needs again.
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind.fired() && b.work.is_none()) {
                self.begin(n);
                if self.building(n).is_some_and(|b| b.work.is_some()) {
                    self.share_energy();
                    return false;
                }
            }
        }
        again
    }
}

fn share(supply: i32, demand: i32) -> u16 {
    if demand == 0 { 1000 } else { (supply * 1000 / demand).clamp(0, 1000) as u16 }
}
