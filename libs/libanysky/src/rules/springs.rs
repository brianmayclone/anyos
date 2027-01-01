//! Water from below. Every isle has veins that nobody sees. A dowser finds
//! them, a beam pump lifts their water into a bed that was dug for it. Such a
//! stream gives only what the pump lifts, and runs dry without steam.

use alloc::collections::{BTreeMap, BTreeSet, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::earth::{Dig, Task, JOBS};
use super::island::{index, inside, place, Ground, SIDE};
use super::kinds::Kind;
use super::land::BASE;
use super::research::Topic;
use super::sites::Site;
use super::time::Event;
use super::world::{Building, Note, World};
use super::Refused;
use crate::math::hash;

/// Fields along each side of an area that is searched at once.
pub const AREA: i32 = 8;
const AREAS: i32 = SIDE / AREA;
/// How far beside the area the rod still feels a vein.
pub const FEELS: i32 = 8;
pub const FEE: i64 = 50;
pub const WALK: u64 = 60_000;
/// Veins of an isle and the fields between them, at least.
pub const VEINS: usize = 3;
const APART: i32 = 8;
/// Steps of the excavator until the water comes.
pub const DEPTH: u16 = 20;
/// Water a minute a pumping station and a field take.
pub const STATION: u16 = 30;
pub const ACRE: u16 = 10;
/// Kilowatts all wheels at the water of one pump give together.
pub const WHEELS: i32 = 10;
/// A well where nobody asked for a vein, in test worlds.
const TRICKLE: u16 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Vein {
    pub at: u16,
    /// Water a minute.
    pub gives: u16,
    pub found: bool,
}

/// What the rod did in an area.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pull {
    Strong,
    /// The nearest vein lies this way, one step along each axis.
    Weak([i8; 2]),
    Still,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Walk {
    pub area: u8,
    pub since: u64,
    pub until: u64,
}

/// Where the water of the pumps goes at the moment. Not saved.
#[derive(Clone, PartialEq, Debug, Default)]
struct Flow {
    dry: BTreeSet<u16>,
    /// Who lives on pumped water, and what they get of their need in thousandths.
    grants: BTreeMap<u16, u16>,
    /// The most a wheel gives here.
    wheels: BTreeMap<u16, i32>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Springs {
    pub veins: Vec<Vein>,
    pub searched: BTreeMap<u8, Pull>,
    pub walk: Option<Walk>,
    /// Beds that were dug for the water of a pump. Without this a bed would
    /// become a stream that never ends as soon as its pump is gone.
    pub beds: BTreeSet<u16>,
    flow: Flow,
}

pub fn area_of(x: i32, y: i32) -> Option<u8> {
    inside(x, y).then(|| (y / AREA * AREAS + x / AREA) as u8)
}
/// The left upper field of an area.
pub fn corner_of(area: u8) -> [i32; 2] {
    [i32::from(area) % AREAS * AREA, i32::from(area) / AREAS * AREA]
}
/// Fields between an area and a place, along each axis.
fn beyond(area: u8, at: u16) -> [i32; 2] {
    let (a, p) = (corner_of(area), place(usize::from(at)));
    [0, 1].map(|k| if p[k] < a[k] { p[k] - a[k] } else { (p[k] - a[k] - AREA + 1).max(0) })
}

impl World {
    /// Lay down the veins of an isle, once and for all.
    pub fn lay_veins(&mut self) {
        if self.site == Site::Orbit || !self.springs.veins.is_empty() {
            return;
        }
        let salt = hash(self.seed ^ 0x3E11 ^ (self.site as u32) << 8);
        let mut spots: Vec<(u32, u16)> = (0..self.fields.len()).filter(|i| self.well(*i)).map(|i| (hash(salt ^ i as u32), i as u16)).collect();
        spots.sort_unstable();
        let low = |w: &World, i: u16| { let [x, y] = place(usize::from(i)); w.soil(x, y).into_iter().min().unwrap_or(BASE) };
        let mut chosen: Vec<u16> = Vec::new();
        let most = spots.iter().map(|s| low(self, s.1)).max().unwrap_or(BASE);
        // The first one lies high up. One that leads nowhere is the last resort.
        for (high, runs) in [(true, true), (false, true), (false, false)] {
            let mut tries = 0;
            for (_, at) in &spots {
                if chosen.len() >= if high { 1 } else { VEINS + (salt % 2) as usize } || tries > 60 {
                    break;
                }
                let [x, y] = place(usize::from(*at));
                if high && low(self, *at) + 2 < most || chosen.iter().any(|c| { let [a, b] = place(usize::from(*c)); (a - x).abs().max((b - y).abs()) < APART }) {
                    continue;
                }
                tries += 1;
                if !runs || self.leads_out([x, y]) {
                    chosen.push(*at);
                }
            }
        }
        self.springs.veins = chosen.into_iter().enumerate().map(|(k, at)| Vein {
            at, gives: if k == 0 { [60, 90][(salt >> 4) as usize % 2] } else { [40, 60, 90][hash(salt ^ u32::from(at) << 8) as usize % 3] }, found: false,
        }).collect();
    }
    /// Whether a pump could ever stand around this field.
    fn well(&self, i: usize) -> bool {
        let [x, y] = place(i);
        let ground = (-1..=1).all(|a| (-1..=1).all(|b| self.field(x + a, y + b).ground == Ground::Rock && !self.field(x + a, y + b).made && self.field(x + a, y + b).building == 0));
        ground && self.floor_for(Kind::BeamPump, (0..9).map(|k| [x - 1 + k % 3, y - 1 + k / 3])).is_ok()
    }
    /// Whether any bed leads from here to the rim.
    fn leads_out(&self, [x, y]: [i32; 2]) -> bool {
        let rims = (0..self.fields.len()).filter(|i| self.dry(*i)).map(place).filter(|[a, b]| (0..4).any(|s| { let [p, q] = World::neighbour(*a, *b, s); self.field(p, q).ground == Ground::Sky }));
        let mut near: Vec<(i32, [i32; 2])> = rims.map(|[a, b]| ((a - x).abs() + (b - y).abs(), [a, b])).collect();
        near.sort_unstable();
        near.into_iter().step_by(5).take(6).any(|(_, to)| self.bed_from_pump(x - 1, y - 1, to).is_ok())
    }

    pub fn vein_at(&self, x: i32, y: i32) -> Option<&Vein> {
        self.springs.veins.iter().find(|v| inside(x, y) && usize::from(v.at) == index(x, y))
    }
    /// Water a minute this pump lifts at full speed.
    pub fn yields(&self, b: &Building) -> u16 {
        self.vein_at(b.x + 1, b.y + 1).map_or(TRICKLE, |v| v.gives)
    }

    pub fn can_dowse(&self, x: i32, y: i32) -> Result<u8, Refused> {
        if !self.knows(Topic::Dowsing) {
            return Err(Refused::Unknown);
        }
        if self.site == Site::Orbit {
            return Err(Refused::NoAir);
        }
        let area = area_of(x, y).ok_or(Refused::Sky)?;
        let [a, b] = corner_of(area);
        if !(0..AREA * AREA).any(|i| matches!(self.field(a + i % AREA, b + i / AREA).ground, Ground::Rock | Ground::Water)) {
            return Err(Refused::Sky);
        }
        if self.springs.searched.contains_key(&area) {
            return Err(Refused::Searched);
        }
        if self.springs.walk.is_some() {
            return Err(Refused::Dowser);
        }
        Ok(area)
    }
    pub(super) fn dowse(&mut self, x: i32, y: i32) -> Result<(), Refused> {
        let area = self.can_dowse(x, y)?;
        self.pay(FEE, &[])?;
        let until = self.now + WALK;
        self.springs.walk = Some(Walk { area, since: self.now, until });
        self.at(until, Event::Dowsed);
        Ok(())
    }
    /// The dowser has walked the whole area.
    pub(super) fn dowsed(&mut self) {
        let Some(Walk { area, .. }) = self.springs.walk.take() else { return };
        let (mut pull, mut best) = (Pull::Still, FEELS);
        for v in &mut self.springs.veins {
            let d = beyond(area, v.at);
            if d == [0, 0] {
                v.found = true;
                (pull, best) = (Pull::Strong, -1);
            } else if d[0].abs().max(d[1].abs()) <= best {
                best = d[0].abs().max(d[1].abs()) - 1;
                pull = Pull::Weak(d.map(|v| v.signum() as i8));
            }
        }
        self.springs.searched.insert(area, pull);
        self.say(Note::Dowsed(pull));
    }

    /// The bed for the water of a pump that stands here, or would.
    pub fn bed_from_pump(&self, x: i32, y: i32, to: [i32; 2]) -> Result<Vec<(u16, u8)>, Refused> {
        let b = Building::new(Kind::BeamPump, x, y, 0);
        let top = b.fields().flat_map(|[x, y]| self.corners(x, y)).max().unwrap_or(BASE);
        let begins = b.around().filter(|(_, s)| *s < 4).map(|(p, _)| p).filter(|[a, c]| self.soil(*a, *c).into_iter().min().unwrap_or(0) <= top).collect();
        let under: Vec<[i32; 2]> = b.fields().collect();
        self.downhill(begins, top, None, &under, to)
    }
    /// A pump here and its bed in one go.
    pub(super) fn bore(&mut self, x: i32, y: i32, to: [i32; 2]) -> Result<(), Refused> {
        self.can_build(Kind::BeamPump, x, y, 0)?;
        let bed = self.bed_from_pump(x, y, to)?;
        self.has_machine(Kind::Digger)?;
        self.has_machine(Kind::Dredger)?;
        if self.digs.len() + 2 > JOBS {
            return Err(Refused::Swamped);
        }
        self.pay(Kind::BeamPump.spec().crowns, Kind::BeamPump.spec().goods)?;
        self.found(Kind::BeamPump, x, y, 0);
        self.springs.beds.extend(bed.iter().map(|f| f.0));
        let whole = bed.len() as u32;
        self.digs.push(Dig { task: Task::Canal(bed), whole });
        self.tidy_digs();
        self.lay_out();
        Ok(())
    }
    /// A new pump begins as a hole that has to be drilled.
    pub(super) fn drill(&mut self, n: u16) {
        let Some(b) = self.building(n) else { return };
        let at = index(b.x, b.y) as u16;
        self.digs.push(Dig { task: Task::Bore(at, DEPTH), whole: u32::from(DEPTH) });
    }
    /// Whether the excavator has reached the vein below this pump.
    pub fn drilled(&self, b: &Building) -> bool {
        !self.digs.iter().any(|d| matches!(d.task, Task::Bore(at, _) if usize::from(at) == index(b.x, b.y)))
    }
    /// Whether a job to drill still has its pump.
    pub(super) fn bores(&self, at: u16) -> Option<u16> {
        let f = self.fields[usize::from(at)];
        f.building.checked_sub(1).filter(|n| self.building(*n).is_some_and(|b| b.kind == Kind::BeamPump && index(b.x, b.y) == usize::from(at)))
    }

    /// Water from a pump, not from a stream that was always there.
    pub fn pumped(&self, i: usize) -> bool {
        self.springs.beds.contains(&(i as u16))
    }
    /// A bed without water, only puddles are left in it.
    pub fn runs_dry(&self, i: usize) -> bool {
        self.springs.flow.dry.contains(&(i as u16))
    }
    /// What this building gets of the water it needs, in thousandths.
    pub fn granted(&self, n: u16) -> u16 {
        self.springs.flow.grants.get(&n).copied().unwrap_or(1000)
    }
    /// The most this wheel gives, if it turns in pumped water.
    pub(super) fn turned(&self, n: u16) -> i32 {
        self.springs.flow.wheels.get(&n).copied().unwrap_or(i32::MAX)
    }
    /// Whether a field drinks from the stream beside it.
    pub fn irrigated(&self, n: u16) -> bool {
        self.knows(Topic::Wells) && self.granted(n) == 1000
            && self.building(n).is_some_and(|b| b.kind == Kind::Acre && b.around().any(|([x, y], _)| self.field(x, y).ground == Ground::Water && !self.runs_dry(index(x, y))))
    }
    /// Who drinks from the water of this pump, and what is left, a minute.
    pub fn drinkers(&self, pump: u16) -> (Vec<u16>, u16) {
        let Some(b) = self.building(pump) else { return (Vec::new(), 0) };
        let wet = self.reached(b);
        let list: Vec<u16> = self.springs.flow.grants.keys().copied().filter(|n| self.building(*n).is_some_and(|c| c.around().any(|([x, y], _)| wet.contains_key(&(index(x, y) as u16))))).collect();
        let used: u32 = list.iter().filter_map(|n| Some(u32::from(need(self.building(*n)?.kind)) * u32::from(self.granted(*n)) / 1000)).sum();
        (list, self.streams(b).saturating_sub(used as u16))
    }
    /// Water a minute that comes out of this pump now.
    pub fn streams(&self, b: &Building) -> u16 {
        if b.on && self.drilled(b) { (u32::from(self.yields(b)) * u32::from(b.rate) / 1000) as u16 } else { 0 }
    }

    /// The fields its water gets to, with the way there.
    fn reached(&self, b: &Building) -> BTreeMap<u16, u16> {
        let mut seen: BTreeMap<u16, u16> = BTreeMap::new();
        let mut open = BinaryHeap::new();
        for ([x, y], _) in b.around() {
            let i = index(x, y) as u16;
            if self.pumped(usize::from(i)) && self.field(x, y).ground == Ground::Water {
                open.push(Reverse((1, i)));
            }
        }
        while let Some(Reverse((far, i))) = open.pop() {
            if seen.contains_key(&i) {
                continue;
            }
            seen.insert(i, far);
            let [x, y] = place(usize::from(i));
            for side in 0..4 {
                let [a, c] = World::neighbour(x, y, side);
                if inside(a, c) && self.pumped(index(a, c)) && self.field(a, c).ground == Ground::Water && self.field(a, c).level <= self.field(x, y).level {
                    open.push(Reverse((far + 1, index(a, c) as u16)));
                }
            }
        }
        seen
    }

    /// Find out where the water of the pumps goes and who gets how much.
    pub(super) fn share_water(&mut self) {
        if self.springs.beds.is_empty() {
            self.flows(Flow::default());
            return;
        }
        // The lake of a weir belongs to the stream it holds back.
        let water = |w: &World, i: u16| w.fields[usize::from(i)].ground == Ground::Water;
        let planned: BTreeSet<u16> = self.digs.iter().filter_map(|d| if let Task::Canal(f) = &d.task { Some(f.iter().map(|f| f.0)) } else { None }).flatten().collect();
        let mut beds = core::mem::take(&mut self.springs.beds);
        beds.retain(|i| water(self, *i) || planned.contains(i));
        let mut open: Vec<u16> = beds.iter().copied().filter(|i| water(self, *i)).collect();
        while let Some(i) = open.pop() {
            let [x, y] = place(usize::from(i));
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                if inside(a, b) && self.field(a, b).pond && self.field(a, b).level == self.field(x, y).level && beds.insert(index(a, b) as u16) {
                    open.push(index(a, b) as u16);
                }
            }
        }
        self.springs.beds = beds;

        // Where a stream that was always there flows into such a bed, its water does too.
        let drains: BTreeMap<u16, u8> = self.drains().into_iter().filter_map(|(i, s)| Some((i as u16, s?))).collect();
        let mut fed: BTreeSet<u16> = BTreeSet::new();
        for start in drains.keys().filter(|i| !self.pumped(usize::from(**i))) {
            let mut i = *start;
            while let Some(side) = drains.get(&i) {
                let [x, y] = place(usize::from(i));
                let [a, b] = World::neighbour(x, y, *side);
                if !inside(a, b) || !self.pumped(index(a, b)) || !water(self, index(a, b) as u16) || !fed.insert(index(a, b) as u16) {
                    break;
                }
                i = index(a, b) as u16;
            }
        }

        // Pumps whose water meets share it.
        let pumps: Vec<u16> = self.all().filter(|(_, b)| b.kind == Kind::BeamPump).map(|(n, _)| n).collect();
        let mut pools: Vec<(BTreeMap<u16, u16>, u32, i32)> = Vec::new();
        for n in pumps {
            let Some(b) = self.building(n) else { continue };
            let gives = u32::from(self.streams(b));
            let (mut wet, mut sum, mut count) = (self.reached(b), gives, i32::from(gives > 0));
            pools.retain_mut(|p| {
                if gives == 0 || p.1 == 0 || !p.0.keys().any(|i| wet.contains_key(i)) {
                    return true;
                }
                for (i, far) in &p.0 {
                    wet.entry(*i).and_modify(|f| *f = (*f).min(*far)).or_insert(*far);
                }
                sum += p.1;
                count += p.2;
                false
            });
            pools.push((wet, sum, count));
        }
        let mut flow = Flow::default();
        for i in &self.springs.beds {
            if water(self, *i) && !fed.contains(i) && !pools.iter().any(|p| p.1 > 0 && p.0.contains_key(i)) {
                flow.dry.insert(*i);
            }
        }
        // Those who touch a stream that never ends need none of it.
        let beside = |b: &Building| b.around().map(|([x, y], _)| index(x, y) as u16).filter(|i| water(self, *i)).collect::<Vec<u16>>();
        let users: Vec<(u16, Kind, Vec<u16>)> = self.all().filter(|(_, b)| matches!(b.kind, Kind::Pump | Kind::Acre | Kind::WaterWheel)).map(|(n, b)| (n, b.kind, beside(b)))
            .filter(|(_, _, at)| !at.is_empty() && at.iter().all(|i| self.pumped(usize::from(*i)) && !fed.contains(i))).collect();
        for (n, kind, _) in &users {
            if *kind == Kind::WaterWheel { flow.wheels.insert(*n, 0); } else { flow.grants.insert(*n, 0); }
        }
        for (wet, mut left, count) in pools.into_iter().filter(|p| p.1 > 0) {
            let mut mine: Vec<(u16, u16, Kind)> = users.iter().filter_map(|(n, kind, at)| Some((at.iter().filter_map(|i| wet.get(i)).min().copied()?, *n, *kind))).collect();
            mine.sort_unstable();
            let wheels = mine.iter().filter(|m| m.2 == Kind::WaterWheel && self.building(m.1).is_some_and(|b| b.on)).count() as i32;
            for (_, n, kind) in mine {
                if kind == Kind::WaterWheel {
                    flow.wheels.insert(n, WHEELS * count / wheels.max(1));
                    continue;
                }
                let asks = u32::from(need(kind));
                // A field is watered as a whole or not at all.
                let gets = if self.building(n).is_some_and(|b| b.on) && (kind != Kind::Acre || left >= asks) { left.min(asks) } else { 0 };
                left -= gets;
                flow.grants.insert(n, (gets * 1000 / asks) as u16);
            }
        }
        self.flows(flow);
    }
    fn flows(&mut self, flow: Flow) {
        if self.springs.flow.dry != flow.dry {
            // The ground looks different now.
            self.changed = self.changed.wrapping_add(1);
        }
        self.springs.flow = flow;
    }
}

fn need(kind: Kind) -> u16 {
    if kind == Kind::Acre { ACRE } else { STATION }
}
