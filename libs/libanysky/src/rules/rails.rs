//! The railway. A line is all track that hangs together, with its stations and
//! one train. The crane of a station reaches everything within three fields:
//! it brings machines what they need, takes what they made, and where a depot
//! is near, the train exchanges goods with the stock. Trains run on steam, no
//! storm has ever stopped one.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use super::goods::{self, Good};
use super::island::{index, inside, place};
use super::kinds::{wants, Kind};
use super::land::Lie;
use super::people::NEEDS;
use super::research::Topic;
use super::time::Event;
use super::world::World;
use super::Refused;

/// How far a crane reaches.
pub const CRANE: i32 = 3;
/// Loading at a station.
pub const STOP: u64 = 4000;
/// Fields a tender lasts, and what one briquette gives.
const TENDER: u16 = 120;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Train {
    pub large: bool,
    /// The station it stands at or runs to.
    pub to: u16,
    /// Fields from its rear end to where it stops, the first ones are below it
    /// when it leaves.
    pub way: Vec<u16>,
    pub since: u64,
    pub until: u64,
    pub stands: bool,
    /// Not yet there: it only cleared a junction so often.
    pub shunts: u8,
    /// Whether the engine is at the front end of the way.
    pub pulls: bool,
    pub load: [u16; goods::COUNT],
    /// Fields it still gets with what is in its tender.
    pub fuel: u16,
    pub trips: u32,
}

impl Train {
    /// Fields it covers.
    pub fn length(large: bool) -> usize {
        if large { 6 } else { 4 }
    }
    /// Pieces of all goods together.
    pub fn space(large: bool) -> u16 {
        if large { 120 } else { 40 }
    }
    fn pace(large: bool) -> u64 {
        if large { 120 } else { 160 }
    }
    pub fn price(large: bool) -> (i64, &'static [(Good, u16)]) {
        if large { (1800, &[(Good::Steel, 30), (Good::Brass, 20), (Good::Gear, 12)]) } else { (600, &[(Good::Steel, 12), (Good::Brass, 8), (Good::Gear, 4)]) }
    }
    pub fn count(&self) -> u16 {
        self.load.iter().sum()
    }
    /// How many fields its front end is along the way.
    pub fn front(&self, now: u64) -> f32 {
        let (first, last) = (Train::length(self.large) as f32, self.way.len() as f32);
        if self.stands || self.until <= self.since {
            return last;
        }
        // Slow at both ends.
        let k = (now.saturating_sub(self.since) as f32 / (self.until - self.since) as f32).clamp(0.0, 1.0);
        let soft = (3.0 / (last - first).max(1.0)).min(0.5);
        let top = 1.0 / (1.0 - soft);
        let k = if k < soft { top * k * k / (2.0 * soft) } else if k > 1.0 - soft { 1.0 - top * (1.0 - k) * (1.0 - k) / (2.0 * soft) } else { top * (k - soft / 2.0) };
        first + (last - first) * k
    }
}

/// Track that hangs together.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Line {
    /// In the order the train visits them.
    pub stations: Vec<u16>,
    pub depot: bool,
    pub train: Option<u16>,
}

impl World {
    fn rail(&self, i: usize) -> bool {
        self.fields[i].top.rail()
    }
    /// The fields around one that can be reached from it without a step.
    fn beside(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let [x, y] = place(i);
        (0..4u8).filter_map(move |side| {
            let [nx, ny] = World::neighbour(x, y, side);
            let near = inside(nx, ny) && if self.field(nx, ny).building > 0 { self.touches(x, y, side) } else { self.joins(x, y, side) };
            near.then(|| index(nx, ny))
        })
    }
    /// Whether track may lie here: after each ramp it needs a level field, or
    /// the train would not get up.
    pub(super) fn gentle(&self, x: i32, y: i32) -> bool {
        if self.knows(Topic::Rack) {
            return true;
        }
        let steep = |x: i32, y: i32| matches!(self.lie(x, y), Lie::Ramp(_));
        // Only fields in the direction of the slope matter.
        let along = |x: i32, y: i32| match self.lie(x, y) { Lie::Ramp(s) => Some([s, (s + 2) % 4]), _ => None };
        match along(x, y) {
            None => true,
            Some(sides) => !sides.into_iter().any(|s| { let [a, b] = World::neighbour(x, y, s); self.field(a, b).top.rail() && steep(a, b) && self.joins(x, y, s) }),
        }
    }

    /// The nearest field that is a goal, with the way there, without the start.
    fn track(&self, from: usize, blocked: &[u16], goal: impl Fn(usize) -> bool) -> Option<Vec<u16>> {
        let mut back = vec![usize::MAX; self.fields.len()];
        for b in blocked {
            back[*b as usize] = usize::MAX - 1;
        }
        back[from] = from;
        let mut open = VecDeque::from([from]);
        while let Some(i) = open.pop_front() {
            if goal(i) {
                let (mut way, mut at) = (Vec::new(), i);
                while at != from {
                    way.push(at as u16);
                    at = back[at];
                }
                way.reverse();
                return Some(way);
            }
            for k in self.beside(i) {
                if back[k] == usize::MAX && self.rail(k) {
                    back[k] = i;
                    open.push_back(k);
                }
            }
        }
        None
    }

    /// The longest way that is nowhere a detour, at most so many fields.
    fn farthest(&self, from: usize, blocked: &[u16], most: usize) -> Vec<u16> {
        let far = core::cell::Cell::new((0, from));
        let mut way = vec![from as u16];
        // Rings around the start: the last field seen is the farthest one.
        let mut seen: Vec<bool> = vec![false; self.fields.len()];
        blocked.iter().for_each(|b| seen[*b as usize] = true);
        seen[from] = true;
        for step in 1..=most {
            let mut next = Vec::new();
            for i in &way {
                for k in self.beside(*i as usize) {
                    if !seen[k] && self.rail(k) {
                        seen[k] = true;
                        next.push(k as u16);
                    }
                }
            }
            let Some(first) = next.first() else { break };
            far.set((step, *first as usize));
            way = next;
        }
        self.track(from, blocked, |i| i == far.get().1).unwrap_or_default()
    }

    fn stops(&self, station: u16, i: usize) -> bool {
        self.beside(i).any(|k| self.fields[k].building == station + 1)
    }

    /// The line a station or train is at.
    pub fn line_of(&self, station: u16) -> Option<&Line> {
        self.lines.iter().find(|l| l.stations.contains(&station))
    }
    pub fn train(&self, n: u16) -> Option<&Train> {
        self.trains.get(n as usize)?.as_ref()
    }

    /// Whether goods come and go here by train.
    pub(super) fn by_rail(&self, n: u16) -> bool {
        self.lines.iter().filter(|l| l.depot && l.train.is_some()).flat_map(|l| &l.stations).any(|s| self.building(*s).is_some_and(|b| b.near.contains(&n)))
    }

    /// Find out again which track belongs together and what cranes reach.
    pub(super) fn find_lines(&mut self) {
        self.lines.clear();
        for n in 0..self.buildings.len() as u16 {
            let Some(b) = self.building(n).filter(|b| b.kind == Kind::Station) else { continue };
            let ([w, h], x, y) = (b.size(), b.x, b.y);
            let near = self.all().filter(|(k, o)| {
                let [ow, oh] = o.size();
                *k != n && o.x < x + w + CRANE && x < o.x + ow + CRANE && o.y < y + h + CRANE && y < o.y + oh + CRANE
            });
            let near: Vec<u16> = near.map(|(k, _)| k).collect();
            if let Some(b) = self.building_mut(n) {
                b.near = near;
            }
        }
        let mut part = vec![0u16; self.fields.len()];
        for start in 0..self.fields.len() {
            if part[start] != 0 || !self.rail(start) {
                continue;
            }
            let mark = self.lines.len() as u16 + 1;
            // Stations in the order they are found from the first field.
            let mut round = |from: usize, mark: u16| {
                let mut stations: Vec<u16> = Vec::new();
                let (mut open, mut last) = (VecDeque::from([from]), from);
                part[from] = mark;
                while let Some(i) = open.pop_front() {
                    last = i;
                    for k in self.beside(i) {
                        let n = self.fields[k].building.wrapping_sub(1);
                        if self.building(n).is_some_and(|b| b.kind == Kind::Station) && !stations.contains(&n) {
                            stations.push(n);
                        }
                        if part[k] != mark && self.rail(k) {
                            part[k] = mark;
                            open.push_back(k);
                        }
                    }
                }
                (stations, last)
            };
            // Once to find an end of the line, once more from there.
            let (_, end) = round(start, u16::MAX);
            let (stations, _) = round(end, mark);
            let depot = stations.iter().any(|s| self.has_depot(*s));
            self.lines.push(Line { stations, depot, train: None });
        }
        for (n, t) in self.trains.iter().enumerate() {
            let line = t.as_ref().and_then(|t| part[*t.way.first()? as usize].checked_sub(1));
            if let Some(line) = line.and_then(|l| self.lines.get_mut(l as usize)) {
                line.train = line.train.or(Some(n as u16));
            }
        }
        self.parts = part;
    }

    fn has_depot(&self, station: u16) -> bool {
        self.building(station).is_some_and(|b| b.near.iter().any(|n| self.building(*n).is_some_and(|b| b.kind == Kind::Depot)))
    }

    /// Whether new track here would join two lines with a train on each.
    pub(super) fn joins_trains(&self, x: i32, y: i32) -> bool {
        let mut found = None;
        self.beside(index(x, y)).filter_map(|k| self.lines.get(self.parts[k].checked_sub(1)? as usize)?.train).any(|t| *found.get_or_insert(t) != t)
    }
    pub(super) fn under_train(&self, i: usize) -> bool {
        self.trains.iter().flatten().any(|t| t.way.contains(&(i as u16)))
    }

    pub fn can_buy_train(&self, station: u16, large: bool) -> Result<Vec<u16>, Refused> {
        if !self.knows(if large { Topic::LargeEngine } else { Topic::Rails }) {
            return Err(Refused::Unknown);
        }
        let line = self.line_of(station).ok_or(Refused::NoTrack)?;
        if line.train.is_some() {
            return Err(Refused::Trains);
        }
        let stop = (0..self.fields.len()).find(|i| self.rail(*i) && self.stops(station, *i)).ok_or(Refused::NoTrack)?;
        // From one end of the line to the other.
        let end = self.farthest(stop, &[], usize::MAX).last().map_or(stop, |e| *e as usize);
        let mut way = self.farthest(end, &[], usize::MAX);
        way.insert(0, end as u16);
        let length = Train::length(large);
        if way.len() < length {
            return Err(Refused::Short);
        }
        let at = way.iter().position(|i| *i as usize == stop).unwrap_or(0);
        let first = at.saturating_sub(length / 2).min(way.len() - length);
        Ok(way[first..first + length].to_vec())
    }

    pub(super) fn buy_train(&mut self, station: u16, large: bool) -> Result<(), Refused> {
        let way = self.can_buy_train(station, large)?;
        let (crowns, list) = Train::price(large);
        self.pay(crowns, list)?;
        let until = self.now + 1000;
        let train = Train { large, to: station, way, since: self.now, until, stands: true, shunts: 0, pulls: true, load: [0; goods::COUNT], fuel: 30, trips: 0 };
        let n = self.trains.iter().position(Option::is_none).unwrap_or(self.trains.len());
        if n == self.trains.len() {
            self.trains.push(None);
        }
        self.trains[n] = Some(train);
        self.at(until, Event::Train(n as u16));
        self.lay_out();
        Ok(())
    }

    pub(super) fn sell_train(&mut self, station: u16) -> Result<(), Refused> {
        let n = self.line_of(station).and_then(|l| l.train).ok_or(Refused::Nothing)?;
        let train = self.trains[n as usize].take().ok_or(Refused::Nothing)?;
        let (crowns, list) = Train::price(train.large);
        self.crowns += crowns;
        for (good, n) in list {
            self.stock[*good as usize] += i32::from(*n);
        }
        for (stock, n) in self.stock.iter_mut().zip(train.load) {
            *stock += i32::from(n);
        }
        let here = self.here;
        self.calendar.heap.retain(|e| (e.0 .2, e.0 .3) != (here, Event::Train(n)));
        self.lay_out();
        Ok(())
    }

    pub(super) fn train_event(&mut self, n: u16) {
        let Some(mut t) = self.train(n).cloned() else { return };
        let length = Train::length(t.large);
        if !t.stands {
            t.stands = true;
            t.way.drain(..t.way.len() - length);
            t.since = self.now;
            t.until = self.now + 300;
            if t.shunts == 0 {
                t.trips = t.trips.wrapping_add(1);
                t.until = self.now + STOP;
                self.exchange(&mut t);
            }
        } else if self.leave(&mut t) {
            let far = (t.way.len() - length) as u16;
            // Without briquettes the crew burns old boards and goes slowly.
            let slow = if t.fuel >= far { 1 } else { 3 };
            t.fuel = t.fuel.saturating_sub(far);
            t.stands = false;
            t.since = self.now;
            t.until = self.now + (u64::from(far) + 3) * Train::pace(t.large) * slow;
        } else {
            t.since = self.now;
            t.until = self.now + 2000;
            self.exchange(&mut t);
        }
        self.at(t.until, Event::Train(n));
        self.trains[n as usize] = Some(t);
    }

    /// Find the way to the next station. False if there is none.
    fn leave(&self, t: &mut Train) -> bool {
        let line = t.way.first().and_then(|i| self.parts[*i as usize].checked_sub(1)).and_then(|l| self.lines.get(l as usize));
        let Some(list) = line.map(|l| &l.stations).filter(|l| !l.is_empty()) else { return false };
        let to = match list.iter().position(|s| *s == t.to) {
            Some(i) if t.shunts == 0 => list[(i + 1) % list.len()],
            Some(i) => list[i],
            None => list[0],
        };
        if to == t.to && t.shunts == 0 {
            return false;
        }
        t.to = to;
        let body = t.way.clone();
        if body.iter().any(|i| self.stops(to, *i as usize)) {
            t.shunts = 0;
            return true;
        }
        let behind: Vec<u16> = body.iter().rev().copied().collect();
        let ways = [&body, &behind].map(|b| self.way_on(b, to));
        let back = match (&ways[0], &ways[1]) { (Some(a), Some(b)) => b.len() < a.len(), (None, Some(_)) => true, _ => false };
        let [ahead, behind_way] = ways;
        if let Some(way) = if back { behind_way } else { ahead } {
            (t.way, t.pulls, t.shunts) = (way, t.pulls != back, 0);
            return true;
        }
        // The train stands on the junction it needs: clear it, then go back.
        for (b, back) in [(&body, false), (&behind, true)] {
            let from = b[b.len() - 1];
            let way = self.farthest(from as usize, b, b.len());
            let there: Vec<u16> = b.iter().chain(&way).copied().collect();
            let turned: Vec<u16> = there[way.len()..].iter().rev().copied().collect();
            if t.shunts < 3 && !way.is_empty() && self.way_on(&turned, to).is_some() {
                (t.way, t.pulls, t.shunts) = (there, t.pulls != back, t.shunts + 1);
                return true;
            }
        }
        // Better through itself than never again.
        let from = body[body.len() - 1] as usize;
        let Some(way) = self.track(from, &[], |i| self.stops(to, i)) else { return false };
        t.way.extend(way);
        t.shunts = 0;
        true
    }

    /// The way for a train that stands on these fields, on past the first field
    /// of the station, so that its middle stops there and not its front.
    fn way_on(&self, body: &[u16], to: u16) -> Option<Vec<u16>> {
        let from = *body.last()?;
        let way = self.track(from as usize, body, |i| self.stops(to, i))?;
        let mut way: Vec<u16> = body.iter().chain(&way).copied().collect();
        for _ in 0..body.len() / 2 + 1 {
            let [a, b] = [way[way.len() - 2], way[way.len() - 1]].map(|i| place(i as usize));
            let next = [2 * b[0] - a[0], 2 * b[1] - a[1]];
            let i = if inside(next[0], next[1]) { index(next[0], next[1]) } else { break };
            let last = way.len() - 1;
            if !self.beside(way[last] as usize).any(|k| k == i) || !self.rail(i) || way.contains(&(i as u16)) {
                break;
            }
            way.push(i as u16);
        }
        Some(way)
    }

    /// What a machine still takes of the material in this place of its recipe.
    fn gap(&self, n: u16, i: usize) -> u16 {
        let Some(b) = self.building(n).filter(|b| b.on) else { return 0 };
        let Some(t) = b.kind.spec().recipe.as_ref().and_then(|r| r.takes.get(i)) else { return 0 };
        wants(b.kind, t.0).saturating_sub(b.has[i] + b.coming[i])
    }

    /// The crane at work.
    fn exchange(&mut self, t: &mut Train) {
        let Some(near) = self.building(t.to).filter(|b| b.on).map(|b| b.near.clone()) else { return };
        let Some(line) = self.line_of(t.to).cloned() else { return };
        let space = Train::space(t.large);
        let here = self.has_depot(t.to);
        for &n in &near {
            let Some(r) = self.building(n).and_then(|b| b.kind.spec().recipe.as_ref()) else { continue };
            for (i, (good, _)) in r.takes.iter().enumerate() {
                let give = self.gap(n, i).min(t.load[*good as usize]);
                t.load[*good as usize] -= give;
                if let Some(b) = self.building_mut(n) {
                    b.has[i] += give;
                }
            }
            self.supplied(n);
        }
        // What the machines at all the other stations wait for.
        let mut asked = [0u16; goods::COUNT];
        for s in line.stations.iter().filter(|s| **s != t.to) {
            for &n in self.building(*s).map_or(&[][..], |b| &b.near[..]) {
                let takes = self.building(n).and_then(|b| b.kind.spec().recipe.as_ref()).map_or(&[][..], |r| r.takes);
                for (i, (good, _)) in takes.iter().enumerate() {
                    asked[*good as usize] = asked[*good as usize].saturating_add(self.gap(n, i));
                }
            }
        }
        if here {
            self.unload(t);
        }
        for &n in &near {
            let room = self.room();
            let Some(r) = self.building(n).and_then(|b| b.kind.spec().recipe.as_ref()) else { continue };
            for (i, (good, _)) in r.gives.iter().enumerate() {
                let g = *good as usize;
                let free = i32::from(space - t.count());
                let most = if line.depot { room - self.stock[g] - i32::from(t.load[g]) } else { i32::from(asked[g]) - i32::from(t.load[g]) };
                let Some(b) = self.building_mut(n) else { continue };
                let take = i32::from(b.done[i]).min(free).min(most).max(0) as u16;
                b.done[i] -= take;
                t.load[g] += take;
            }
            if here {
                self.unload(t);
            }
            self.begin(n);
        }
        if !here {
            return;
        }
        // A little of everything in turn, until the wagons are full.
        loop {
            let before = t.count();
            for g in 0..goods::COUNT {
                let kept = NEEDS.iter().position(|k| k.0 as usize == g).map_or(0, |k| self.kept[k]);
                let take = i32::from(asked[g].saturating_sub(t.load[g]).min(4).min(space - t.count())).min(self.stock[g] - kept).max(0);
                self.stock[g] -= take;
                t.load[g] += take as u16;
            }
            if t.count() == before {
                break;
            }
        }
        let each = if t.large { 5 } else { 10 };
        while t.fuel + each <= TENDER && self.stock[Good::Briquette as usize] > self.kept[2] {
            self.stock[Good::Briquette as usize] -= 1;
            t.fuel += each;
        }
    }

    fn unload(&mut self, t: &mut Train) {
        let room = self.room();
        for (stock, load) in self.stock.iter_mut().zip(t.load.iter_mut()) {
            let put = i32::from(*load).min(room - *stock).max(0);
            *stock += put;
            *load -= put as u16;
        }
    }
}
