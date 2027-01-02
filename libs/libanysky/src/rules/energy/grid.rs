//! Conductors carry a single voltage. A substation has two terminals, one
//! per voltage. Its low and high terminals are joined by a lossy winding.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;

use super::island::{CABLE, HIGH, LEGACY, MEDIUM, PYLON, SIDE, STATION, VOLTAGE};
use super::{store, Kind, Net, World, BEAT};

pub const fn reach(voltage: u8) -> i32 {
    match voltage {
        MEDIUM => 10,
        HIGH | LEGACY => 15,
        _ => 5,
    }
}

/// The upper wire of the highest masts, well above roofs and trees.
pub(crate) const HIGHEST: f32 = 5.4;
/// Height of the upper wire on a mast of this voltage, in fields.
pub(crate) fn wire_height(voltage: u8) -> f32 {
    if voltage & (HIGH | LEGACY) != 0 { HIGHEST } else if voltage & MEDIUM != 0 { 3.35 } else { 2.6 }
}
/// The lower wire hangs so far below it.
const LOWER: f32 = 0.35;
/// How much wires hang down for their length, four times the depth in the middle.
pub(crate) const SAG: f32 = 0.18;

impl World {
    /// Whether wires from one field to another stay above the ground.
    pub(super) fn in_sight(&self, from: [i32; 2], to: [i32; 2], voltage: u8) -> bool {
        let d = [to[0] - from[0], to[1] - from[1]].map(|v| v as f32);
        let long = crate::math::sqrt(d[0] * d[0] + d[1] * d[1]);
        let [a, b] = [from, to].map(|[x, y]| self.plane(x, y)[0] + wire_height(voltage) - LOWER);
        let steps = long as i32 * 2;
        (1..steps).all(|i| {
            let t = i as f32 / steps as f32;
            let wire = a + (b - a) * t - SAG * long * t * (1.0 - t);
            wire > self.height_at(from[0] as f32 + 0.5 + d[0] * t, from[1] as f32 + 0.5 + d[1] * t)
        })
    }
}

fn terminals(line: u8) -> (u8, u8) {
    let high = line & VOLTAGE;
    if line & STATION == 0 {
        return (high, high);
    }
    (if high == HIGH { MEDIUM } else { 0 }, high)
}

/// The voltage at a shared contact. A building connects to low voltage only.
fn contact(a: u8, b: u8) -> Option<u8> {
    let (low, high) = terminals(a);
    let (other_low, other_high) = terminals(b);
    if low == other_low || low == other_high {
        Some(low)
    } else if high == other_low || high == other_high {
        Some(high)
    } else {
        None
    }
}

/// Used for the same orthogonal connections in the simulation and the model.
pub fn connected(a: u8, b: u8) -> bool {
    a & CABLE != 0 && b & CABLE != 0 && contact(a, b).is_some()
}

/// Record which trades are needed on this island. A vacant post disconnects
/// its equipment, while each field remains a maintenance target.
#[derive(Default, Clone, Debug, PartialEq)]
pub(super) struct Posts {
    needed: u8,
    vacant: u8,
}

impl Posts {
    pub(super) fn check(&mut self, w: &World, line: u8) -> bool {
        if line & (PYLON | STATION) == 0 || line & LEGACY != 0 {
            return true;
        }
        let voltage = line & VOLTAGE;
        let flag = voltage.max(1);
        if self.needed & flag == 0 {
            self.needed |= flag;
            if !w.qualified(voltage) {
                self.vacant |= flag;
            }
        }
        self.vacant & flag == 0
    }

    pub(super) fn changed(&self, w: &World) -> bool {
        [0, MEDIUM, HIGH].into_iter().any(|v| {
            self.needed & v.max(1) != 0 && (self.vacant & v.max(1) == 0) != w.qualified(v)
        })
    }
}

// Retain parts per million until every route is known. Rounding at each
// field in kW would erase the distinction between a short and a long line.
const FULL: u32 = 1_000_000;
const TRANSFORMER: u32 = 950_000;
const AREA: usize = (SIDE * SIDE) as usize;

fn terminal(i: usize, line: u8, voltage: u8) -> usize {
    if line & STATION != 0 && line & VOLTAGE == voltage { AREA + i } else { i }
}

fn machine(n: u16) -> usize {
    2 * AREA + usize::from(n)
}

#[derive(Default, Clone, Debug, PartialEq)]
pub(super) struct Grid {
    transformed: bool,
    edges: BTreeMap<usize, Vec<(usize, u32)>>,
    routes: BTreeMap<u16, BTreeMap<u16, u32>>,
    pub(super) flows: Vec<(u16, i32)>,
}

impl Grid {
    fn join(&mut self, a: usize, b: usize, efficiency: u32) {
        self.edges.entry(a).or_default().push((b, efficiency));
        self.edges.entry(b).or_default().push((a, efficiency));
    }

    pub(super) fn transformed(&self) -> bool {
        self.transformed
    }

    pub(super) fn transformer(&mut self, i: usize) {
        self.transformed = true;
        self.join(i, AREA + i, TRANSFORMER);
    }

    pub(super) fn wire(&mut self, i: usize, a: u8, k: usize, b: u8, distance: f32) {
        let Some(v) = contact(a, b) else { return };
        let per_field = match v { MEDIUM => 10_000, HIGH => 3_000, _ => 0 };
        let carried = FULL - (distance * per_field as f32 + 0.5) as u32;
        self.join(terminal(i, a, v), terminal(k, b, v), carried);
    }

    pub(super) fn attach(&mut self, i: usize, n: u16) {
        self.join(i, machine(n), FULL);
    }

    /// Retain the most efficient route for each source/consumer pair until
    /// the layout changes. Cycles never increase delivered power.
    fn efficiencies(&self, source: u16) -> BTreeMap<u16, u32> {
        let mut best = BTreeMap::new();
        let mut open = BinaryHeap::new();
        let mut loads = BTreeMap::new();
        best.insert(machine(source), FULL);
        open.push((FULL, machine(source)));
        while let Some((amount, node)) = open.pop() {
            if best[&node] != amount { continue; }
            if node >= 2 * AREA {
                loads.insert((node - 2 * AREA) as u16, amount);
            }
            let Some(edges) = self.edges.get(&node) else { continue };
            for &(next, efficiency) in edges {
                let left = (u64::from(amount) * u64::from(efficiency) / u64::from(FULL)) as u32;
                let previous = best.entry(next).or_insert(0);
                if left > *previous {
                    *previous = left;
                    open.push((left, next));
                }
            }
        }
        loads
    }

    pub(super) fn prepare(&mut self, w: &World, members: &[u16]) {
        if self.transformed {
            for &n in members {
                let Some(b) = w.building(n) else { continue };
                if b.kind.dynamo() || matches!(b.kind, Kind::Battery | Kind::Screw | Kind::Fusion | Kind::WastePlant) {
                    self.routes.insert(n, self.efficiencies(n));
                }
            }
        }
        self.edges.clear();
    }

    /// Sources share the load in proportion to production. Every consumer
    /// receives its share in proportion to demand, as on an ordinary net.
    fn ratio(&self, source: u16, loads: &[(u16, i32)]) -> i64 {
        let Some(paths) = self.routes.get(&source) else { return 0 };
        // To give each customer the same share of its request, the source
        // must send demand / efficiency to each. Weigh the reciprocal costs
        // in millionths and round the aggregate delivery down.
        let mut need = 0;
        let mut sent = 0;
        let full = i64::from(FULL);
        for &(n, kw) in loads {
            if kw <= 0 { continue; }
            let ratio = i64::from(paths.get(&n).copied().unwrap_or(0));
            if ratio == 0 { return 0; }
            need += i64::from(kw);
            sent += (i64::from(kw) * full * full + ratio - 1) / ratio;
        }
        if need == 0 { full } else { need * full * full / sent }
    }

    fn mix(&self, generators: &[(u16, i32)], loads: &[(u16, i32)]) -> i64 {
        let mut carried = 0;
        let mut made = 0;
        for &(source, kw) in generators {
            made += i64::from(kw);
            carried += i64::from(kw) * self.ratio(source, loads);
        }
        if made == 0 { 0 } else { carried / made }
    }
}

fn output(input: i32, efficiency: i64) -> i32 {
    (i64::from(input) * efficiency / i64::from(FULL)) as i32
}

fn input(output: i32, efficiency: i64) -> i32 {
    ((i64::from(output) * i64::from(FULL) + efficiency - 1) / efficiency).min(i64::from(i32::MAX)) as i32
}

impl Net {
    /// Charge on the route to each battery, or draw enough power at its
    /// terminals to cover the shortfall after transmission. Reserve exactly
    /// these amounts for the next storage beat.
    pub(super) fn transmit(&mut self, w: &World, generators: &[(u16, i32)], loads: &[(u16, i32)], gross: i32) {
        self.grid.flows.clear();
        self.flow = 0;
        let delivery = self.grid.mix(generators, loads);
        self.supply = output(gross, delivery);
        let charging = self.supply > self.demand;
        let mut spare = if charging { gross - input(self.demand, delivery) } else { 0 };
        for &n in &self.members {
            let Some(b) = w.building(n).filter(|b| matches!(b.kind, Kind::Battery | Kind::Screw)) else { continue };
            let Some((most, limit)) = store(b) else { continue };
            if charging {
                if spare <= 0 { break; }
                let room = limit.min((most - b.charge) as i32 / BEAT);
                let efficiency = self.grid.mix(generators, &[(n, room)]);
                let stored = room.min(output(spare, efficiency));
                if stored == 0 { continue; }
                // Unless the battery hits its limit, the full surplus goes
                // into this cable. Count fractional kW lost to rounding once.
                let sent = if stored < room { spare } else { input(stored, efficiency) };
                spare -= sent;
                self.grid.flows.push((n, stored));
                self.flow += stored;
                self.supply = self.demand + self.flow + output(spare, delivery);
            } else {
                let missing = self.demand - self.supply;
                if missing <= 0 { break; }
                let efficiency = self.grid.ratio(n, loads) * i64::from(w.line_efficiency(self)) / 100;
                if efficiency == 0 { continue; }
                let available = limit.min(b.charge as i32 / BEAT);
                let drawn = input(missing, efficiency).min(available);
                let received = output(drawn, efficiency);
                if received == 0 { continue; }
                self.supply += received;
                self.grid.flows.push((n, -drawn));
                self.flow -= drawn;
            }
        }
        self.loss = gross + (-self.flow).max(0) - self.supply;
    }
}
