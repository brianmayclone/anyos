//! Steam and current. Every connected net shares what its sources give. Steam
//! loses a little with every pipe but no storm can stop it, current is the
//! other way round.

use alloc::vec;
use alloc::vec::Vec;

use super::island::{index, inside, place, CABLE, PIPE};
use super::kinds::Kind;
use super::research::Topic;
use super::weather;
use super::world::World;

pub const BOILER: i32 = 100;
pub const TURBINE: i32 = 60;
/// Pipes that lose one kilowatt together.
const LOSS: i32 = 4;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Net {
    pub power: bool,
    pub members: Vec<u16>,
    pub lines: i32,
    pub supply: i32,
    pub demand: i32,
    /// What everybody gets of what they need, in thousandths.
    pub share: u16,
}

fn uses(kind: Kind, power: bool) -> i32 {
    if power { kind.spec().power } else { kind.spec().steam }
}
fn joins(kind: Kind, power: bool) -> bool {
    let source = if power { matches!(kind, Kind::Turbine | Kind::Wind | Kind::Solar) } else { kind == Kind::Boiler };
    source || uses(kind, power) > 0
}

impl World {
    pub(super) fn find_nets(&mut self) {
        self.nets.clear();
        for power in [false, true] {
            let line = if power { CABLE } else { PIPE };
            let mut seen = vec![false; self.fields.len()];
            let mut taken = vec![false; self.buildings.len()];
            for start in 0..self.fields.len() {
                if seen[start] || self.fields[start].above & line == 0 {
                    continue;
                }
                let mut net = Net { power, ..Net::default() };
                let mut open = vec![start];
                seen[start] = true;
                while let Some(i) = open.pop() {
                    net.lines += 1;
                    let [x, y] = place(i);
                    for side in 0..4 {
                        let [nx, ny] = World::neighbour(x, y, side);
                        if !inside(nx, ny) {
                            continue;
                        }
                        let k = index(nx, ny);
                        let f = self.fields[k];
                        if f.above & line != 0 && !seen[k] {
                            seen[k] = true;
                            open.push(k);
                        }
                        let n = f.building.wrapping_sub(1);
                        let Some(b) = self.building(n).filter(|b| f.building > 0 && joins(b.kind, power) && !taken[n as usize]) else { continue };
                        taken[n as usize] = true;
                        net.members.push(n);
                        // A machine passes on what its other sides touch.
                        for ([ax, ay], _) in b.around() {
                            let a = index(ax, ay);
                            if self.fields[a].above & line != 0 && !seen[a] {
                                seen[a] = true;
                                open.push(a);
                            }
                        }
                    }
                }
                net.members.sort_unstable();
                self.nets.push(net);
            }
        }
    }

    pub fn net_of(&self, n: u16, power: bool) -> Option<&Net> {
        self.nets.iter().find(|t| t.power == power && t.members.binary_search(&n).is_ok())
    }

    /// Whether anybody waits for the steam of this boiler.
    pub(super) fn steam_wanted(&self, n: u16) -> bool {
        self.net_of(n, false).is_some_and(|t| t.demand > 0)
    }

    /// Share steam and current anew and set the speed of every machine.
    pub(super) fn share_energy(&mut self) {
        let mut nets = core::mem::take(&mut self.nets);
        let need = |w: &World, net: &Net| -> i32 { net.members.iter().filter_map(|&n| w.building(n)).filter(|b| b.on).map(|b| uses(b.kind, net.power)).sum() };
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
            let hot = net.members.iter().filter(|&&n| self.building(n).is_some_and(|b| b.kind == Kind::Boiler && b.work.is_some())).count() as i32;
            net.supply = (hot * BOILER - net.lines / LOSS).max(0);
            net.share = share(net.supply, net.demand);
        }
        let hands = self.hands;
        let level = |b: &super::world::Building| i32::from(if b.kind.spec().workers == 0 { 1000 } else { hands[usize::from(b.kind.spec().mechanics)] });
        let steam_for = |nets: &[Net], n: u16| nets.iter().find(|t| !t.power && t.members.binary_search(&n).is_ok()).map_or(0, |t| i32::from(t.share));
        let mut rates: Vec<(u16, u16)> = Vec::new();
        let (wind, sun) = (weather::wind(self.seed, self.now), weather::sun(self.now));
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
            for &n in &nets[k].members {
                let Some(b) = self.building(n).filter(|b| b.on) else { continue };
                let gives = match b.kind {
                    Kind::Turbine if nets[k].demand > 0 => TURBINE * steam_for(&nets, n) / 1000,
                    Kind::Wind => wind,
                    Kind::Solar => 40 * sun / 1000,
                    _ => continue,
                };
                let gives = gives * level(b) / 1000;
                supply += gives;
                rates.push((n, (gives * 1000 / 60).clamp(0, 1000) as u16));
            }
            nets[k].supply = supply * left / 1000;
            nets[k].share = share(nets[k].supply, nets[k].demand);
        }
        for (n, b) in self.all() {
            if matches!(b.kind, Kind::Turbine | Kind::Wind | Kind::Solar) {
                if !rates.iter().any(|r| r.0 == n) {
                    rates.push((n, 0));
                }
                continue;
            }
            let mut rate = if b.on { level(b) } else { 0 };
            for power in [false, true] {
                if uses(b.kind, power) > 0 {
                    let share = nets.iter().find(|t| t.power == power && t.members.binary_search(&n).is_ok()).map_or(0, |t| i32::from(t.share));
                    rate = rate * share / 1000;
                    if power && self.storm == 2 {
                        rate /= 2;
                    }
                }
            }
            rates.push((n, rate as u16));
        }
        self.nets = nets;
        for (n, rate) in rates {
            if self.building(n).is_some_and(|b| b.rate != rate || b.work.is_some_and(|w| w.rate != rate)) {
                self.set_rate(n, rate);
            }
        }
        // Boilers that somebody needs again.
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind == Kind::Boiler && b.work.is_none()) {
                self.begin(n);
                if self.building(n).is_some_and(|b| b.work.is_some()) {
                    return self.share_energy();
                }
            }
        }
    }
}

fn share(supply: i32, demand: i32) -> u16 {
    if demand == 0 { 1000 } else { (supply * 1000 / demand).clamp(0, 1000) as u16 }
}
