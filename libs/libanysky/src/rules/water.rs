//! What can be done with streams: new beds, weirs that make a lake, and the
//! great screw that lifts water where there is current to spare.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::earth::Task;
use super::island::{index, inside, place, Ground, Top};
use super::kinds::Kind;
use super::land::BASE;
use super::world::{Building, World};
use super::Refused;

/// Fields of the longest bed that is dug at once.
pub const LONG: usize = 40;
/// How far a weir fills the ground around it, and with how many fields.
pub const FILLS: i32 = 6;
pub const LAKE: usize = 30;
/// Kilojoules in one field of an upper lake, and how much the screw gives.
pub const DEEP: u32 = 1000;
pub const SCREW: i32 = 100;
/// The lake must be this close to the screw.
const CLOSE: i32 = 12;

impl World {
    /// Bare rock where a bed may be dug.
    pub(super) fn dry(&self, i: usize) -> bool {
        let f = self.fields[i];
        f.ground == Ground::Rock && f.building == 0 && f.top == Top::Free && f.above == 0 && !self.settled(i)
    }
    pub(super) fn wet(&mut self, i: usize, level: u8) {
        let f = &mut self.fields[i];
        (f.ground, f.level, f.dug) = (Ground::Water, level, true);
    }

    /// The bed from the water at `from` to the rim or to other water at `to`,
    /// downhill all the way.
    pub fn bed(&self, from: [i32; 2], to: [i32; 2]) -> Result<Vec<(u16, u8)>, Refused> {
        let ground = |[x, y]: [i32; 2]| self.field(x, y).ground;
        let beside = |[x, y]: [i32; 2]| (0..4).map(move |s| World::neighbour(x, y, s));
        if !inside(from[0], from[1]) || !inside(to[0], to[1]) {
            return Err(Refused::Sky);
        }
        let source = if ground(from) == Ground::Water { Some(from) } else { beside(from).filter(|p| ground(*p) == Ground::Water).max_by_key(|[x, y]| self.field(*x, *y).level) };
        let Some(source) = source else {
            // Or from a pump, if its first bed was filled in again.
            let pump = beside(from).chain([from]).filter_map(|[x, y]| self.building(self.field(x, y).building.checked_sub(1)?)).find(|b| b.kind == Kind::BeamPump);
            return pump.map_or(Err(Refused::Source), |b| self.bed_from_pump(b.x, b.y, to));
        };
        let begins: Vec<[i32; 2]> = if ground(from) == Ground::Water { beside(from).collect() } else { vec![from] };
        let top = self.field(source[0], source[1]).level;
        self.downhill(begins, top, Some(source), &[], to)
    }
    /// The same from any of these fields, with the water as high as `top`. Nothing is dug at `under`.
    pub(super) fn downhill(&self, begins: Vec<[i32; 2]>, top: u8, source: Option<[i32; 2]>, under: &[[i32; 2]], to: [i32; 2]) -> Result<Vec<(u16, u8)>, Refused> {
        let ground = |[x, y]: [i32; 2]| self.field(x, y).ground;
        let beside = |[x, y]: [i32; 2]| (0..4).map(move |s| World::neighbour(x, y, s));
        if !inside(to[0], to[1]) {
            return Err(Refused::Sky);
        }
        let ends: Vec<[i32; 2]> = if matches!(ground(to), Ground::Water | Ground::Sky) { beside(to).collect() } else { vec![to] };
        let free = |[x, y]: [i32; 2]| inside(x, y) && self.dry(index(x, y)) && !under.contains(&[x, y]);
        let low = |[x, y]: [i32; 2]| self.soil(x, y).into_iter().min().unwrap_or(BASE);
        let mut price = vec![u32::MAX; self.fields.len()];
        let mut back = vec![usize::MAX; self.fields.len()];
        let mut open = BinaryHeap::new();
        for p in begins.into_iter().filter(|p| free(*p)) {
            let i = index(p[0], p[1]);
            price[i] = u32::from(low(p).saturating_sub(top)) * 6;
            open.push(Reverse((price[i], i)));
        }
        while let Some(Reverse((cost, i))) = open.pop() {
            if cost > price[i] {
                continue;
            }
            let p = place(i);
            if ends.contains(&p) {
                let mut way = vec![i];
                while back[way[way.len() - 1]] != usize::MAX {
                    way.push(back[way[way.len() - 1]]);
                }
                if way.len() > LONG {
                    return Err(Refused::Long);
                }
                let mut level = top;
                let bed: Vec<(u16, u8)> = way.into_iter().rev().map(|i| { level = level.min(low(place(i))); (i as u16, level) }).collect();
                // Into the open sky or into water that is not higher.
                let runs = beside(p).any(|q| ground(q) == Ground::Sky || (Some(q) != source && ground(q) == Ground::Water && self.field(q[0], q[1]).level <= level && !(bed.len() < 3 && self.field(q[0], q[1]).level == top)));
                return if runs { Ok(bed) } else { Err(Refused::Mouth) };
            }
            for q in beside(p).filter(|q| free(*q)) {
                let k = index(q[0], q[1]);
                let more = cost + 4 + u32::from(low(q).saturating_sub(low(p))) * 6;
                if more < price[k] {
                    (price[k], back[k]) = (more, i);
                    open.push(Reverse((more, k)));
                }
            }
        }
        Err(Refused::Mouth)
    }
    pub(super) fn canal(&mut self, from: [i32; 2], to: [i32; 2]) -> Result<(), Refused> {
        if !self.knows(super::research::Topic::Hydraulics) {
            return Err(Refused::Unknown);
        }
        let bed = self.bed(from, to)?;
        // Water of a pump stays water of a pump.
        let begin = place(usize::from(bed[0].0));
        let near: Vec<[i32; 2]> = (0..4).map(|s| World::neighbour(begin[0], begin[1], s)).filter(|[x, y]| inside(*x, *y)).collect();
        let streams: Vec<usize> = near.iter().map(|[x, y]| index(*x, *y)).filter(|i| self.fields[*i].ground == Ground::Water && self.fields[*i].level >= bed[0].1).collect();
        let well = near.iter().any(|[x, y]| self.field(*x, *y).building.checked_sub(1).and_then(|n| self.building(n)).is_some_and(|b| b.kind == Kind::BeamPump));
        let pumped = if streams.is_empty() { well } else { streams.iter().all(|i| self.pumped(*i)) };
        self.has_machine(Kind::Dredger)?;
        if self.digs.len() >= super::earth::JOBS { return Err(Refused::Swamped); }
        if pumped { self.springs.beds.extend(bed.iter().map(|f| f.0)); }
        let whole = bed.len() as u32;
        self.order(Task::Canal(bed), whole)
    }

    /// Whether these fields can lose their water: the rest still runs off, and
    /// nothing that needs it stands dry.
    fn spare(&mut self, fields: &[usize], but: Option<u16>) -> bool {
        let old: Vec<_> = fields.iter().map(|i| self.fields[*i].ground).collect();
        fields.iter().for_each(|i| self.fields[*i].ground = Ground::Rock);
        let runs = self.drains().iter().all(|d| d.1.is_some());
        let stands = self.all().filter(|(n, b)| b.kind.spec().stream && Some(*n) != but).all(|(_, b)| b.around().any(|([x, y], _)| self.field(x, y).ground == Ground::Water));
        fields.iter().zip(old).for_each(|(i, g)| self.fields[*i].ground = g);
        runs && stands
    }
    fn fill_in(&mut self, i: usize) {
        let f = &mut self.fields[i];
        (f.ground, f.level, f.dug, f.pond) = (Ground::Rock, 0, false, false);
    }
    /// Throw a bed that was dug by hand shut again.
    pub(super) fn close_bed(&mut self, i: usize) -> Result<(), Refused> {
        if !self.fields[i].dug {
            return Err(Refused::Nothing);
        }
        if !self.spare(&[i], None) {
            return Err(Refused::Flows);
        }
        self.fill_in(i);
        Ok(())
    }

    /// The level ground beside a weir that would become its lake.
    pub fn basin(&self, b: &Building) -> Vec<(usize, u8)> {
        let mut best: Vec<(usize, u8)> = Vec::new();
        for ([x, y], _) in b.around().filter(|([x, y], _)| self.field(*x, *y).ground == Ground::Water) {
            let level = self.field(x, y).level;
            if best.first().is_some_and(|f| f.1 == level) {
                continue;
            }
            let mut seen = vec![false; self.fields.len()];
            seen[index(x, y)] = true;
            let (mut open, mut at, mut list) = (vec![[x, y]], 0, Vec::new());
            while let Some([x, y]) = open.get(at).copied() {
                at += 1;
                for side in 0..4 {
                    let [p, q] = World::neighbour(x, y, side);
                    let away = (b.x - p).max(p - b.x - 1).max(b.y - q).max(q - b.y - 1);
                    if !inside(p, q) || seen[index(p, q)] || away > FILLS || list.len() >= LAKE {
                        continue;
                    }
                    let i = index(p, q);
                    let f = self.fields[i];
                    let under = b.fields().any(|c| c == [p, q]);
                    // Along the stream as far as it is level, and over flat ground.
                    let on = f.ground == Ground::Water && f.level == level;
                    let new = self.dry(i) && !under && self.soil(p, q) == [level; 4];
                    if on || new {
                        seen[i] = true;
                        open.push([p, q]);
                        if new {
                            list.push((i, level));
                        }
                    }
                }
            }
            if list.len() > best.len() {
                best = list;
            }
        }
        best
    }
    pub(super) fn dam(&mut self, n: u16) {
        let Some(b) = self.building(n).filter(|b| b.kind == Kind::Weir) else { return };
        for (i, level) in self.basin(b) {
            let f = &mut self.fields[i];
            (f.ground, f.level, f.pond) = (Ground::Water, level, true);
        }
    }
    /// The lake of a weir that goes runs dry. Others keep theirs.
    pub(super) fn open_weir(&mut self, n: u16) -> Result<(), Refused> {
        let Some(b) = self.building(n) else { return Ok(()) };
        let (x, y) = (b.x, b.y);
        let ponds: Vec<usize> = (0..self.fields.len()).filter(|i| self.fields[*i].pond).filter(|i| { let [p, q] = place(*i); (x - p).max(p - x - 1).max(y - q).max(q - y - 1) <= FILLS }).collect();
        if !self.spare(&ponds, Some(n)) {
            return Err(Refused::Flows);
        }
        ponds.into_iter().for_each(|i| self.fill_in(i));
        let others: Vec<u16> = self.all().filter(|(k, b)| b.kind == Kind::Weir && *k != n).map(|b| b.0).collect();
        others.into_iter().for_each(|k| self.dam(k));
        Ok(())
    }

    /// Every lake above a step of the stream belongs to one screw.
    pub(super) fn share_lakes(&mut self) {
        if !self.all().any(|(_, b)| b.kind == Kind::Screw) {
            return;
        }
        let mut taken = vec![false; self.fields.len()];
        for n in 0..self.buildings.len() as u16 {
            let Some(b) = self.building(n).filter(|b| b.kind == Kind::Screw) else { continue };
            let (x, y) = (b.x, b.y);
            let beside: Vec<([i32; 2], u8)> = b.around().map(|(p, _)| p).filter(|[x, y]| self.field(*x, *y).ground == Ground::Water).map(|[x, y]| ([x, y], self.field(x, y).level)).collect();
            let low = beside.iter().map(|p| p.1).min().unwrap_or(0);
            let Some((start, level)) = beside.into_iter().filter(|p| p.1 > low).max_by_key(|p| p.1) else {
                if let Some(b) = self.building_mut(n) {
                    (b.pool, b.charge) = (0, 0);
                }
                continue;
            };
            let (mut open, mut at, mut count) = (vec![start], 0, 0u16);
            if !core::mem::replace(&mut taken[index(start[0], start[1])], true) {
                count = 1;
            }
            while let Some([p, q]) = open.get(at).copied() {
                at += 1;
                for side in 0..4 {
                    let [c, d] = World::neighbour(p, q, side);
                    if inside(c, d) && !taken[index(c, d)] && (c - x).abs().max((d - y).abs()) <= CLOSE && self.field(c, d).ground == Ground::Water && self.field(c, d).level == level {
                        taken[index(c, d)] = true;
                        count += 1;
                        open.push([c, d]);
                    }
                }
            }
            if let Some(b) = self.building_mut(n) {
                b.pool = count;
                b.charge = b.charge.min(u32::from(count) * DEEP);
            }
        }
    }
}
