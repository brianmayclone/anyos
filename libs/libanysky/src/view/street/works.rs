//! A road still exists under the barriers. Keep each vehicle on its lane,
//! changing only the parts of the drive the crew has made impassable.

use super::*;
use crate::view::lanes::Spot;

/// Old first and last steps and the new last step of each bypass, last first.
pub(super) type Change = (usize, usize, usize);

pub(super) fn moved_step(mut step: usize, changes: &[Change]) -> usize {
    for &(start, old, new) in changes {
        if step >= old {
            step = step - old + new;
        } else if step > start {
            step = start + (step - start) * (new - start) / (old - start);
        }
    }
    step
}

fn field(s: Spot) -> [i32; 2] {
    [floor(s.at[0]) as i32, floor(s.at[2]) as i32]
}

impl Path {
    /// A customer can load at another side of the building. Join the new
    /// approach before the loading stop and take its return road from there.
    fn new_gate(&mut self, world: &World, first: usize, body: Body, who: Who, cart: &Cart) -> bool {
        let Who::Cart(depot, c) = who else { return false };
        if cart.waiting.is_some() || cart.route.is_empty() {
            return false;
        }
        let mut way: Vec<_> = cart.route.iter().map(|i| place(*i as usize)).collect();
        if cart.trip == Trip::Back {
            way.reverse();
        }
        let Some(home) = yard(world, depot, c, way.first().copied()) else { return false };
        let new = Path::errand(world, &way, &home, body);
        let outward = first < self.stop;
        let before = if outward { self.stop } else { self.len() };
        let open = |s: Spot| {
            let [x, y] = field(s);
            road(world, [x, y]) && !world.road_closed(x, y)
        };
        let off = self.off_ground(world);
        let Some(block) = (first..before).find(|i| { let [x, y] = field(self.spots[*i]); world.road_closed(x, y) && !off.contains(&[x, y]) }) else { return false };
        let Some(start) = (first.max(block.saturating_sub(13))..block).find(|i| open(self.spots[*i])) else { return false };
        let end = if outward { new.stop } else { new.len() - 1 };
        let Some(finish) = (end.saturating_sub(11)..=end).find(|i| open(new.spots[*i])) else { return false };
        let (from, to) = (field(self.spots[start]), field(new.spots[finish]));
        let far = ways::flood(world, to, ways::FAR - 1);
        let Some(route) = ways::route(world, &far, from) else { return false };
        if route.len() < 2 { return false; }
        let Some(bypass) = self.bypass(world, &route, start, new.spots[finish], body) else { return false };
        self.spots.truncate(start);
        self.spots.extend(bypass);
        if outward {
            self.stop = self.spots.len() - 1 + (new.stop - finish);
        }
        self.spots.extend_from_slice(&new.spots[finish + 1..]);
        self.fields = way;
        self.fields.extend(route);
        self.remeasure(world, body);
        true
    }

    /// Bypass each stretch of closed fields. The return trip may need its own
    /// detour even if the outward trip is already past the works.
    pub(super) fn divert(&mut self, world: &World, first: usize, body: Body) -> Vec<Change> {
        let mut changes = Vec::new();
        let off = self.off_ground(world);
        let closed = |i: usize| {
            let [x, y] = field(self.spots[i]);
            world.road_closed(x, y) && !off.contains(&[x, y])
        };
        let mut end = self.len();
        let mut spans = Vec::new();
        while let Some(b) = (first..end).rev().find(|i| closed(*i)) {
            let Some(a) = (first..b).rev().find(|i| !closed(*i)) else { break };
            spans.push((a, b + 1));
            end = a;
        }
        for (a, b) in spans {
            if b >= self.len() || (a..=b).contains(&self.stop) && self.stop > 0 {
                continue;
            }
            // Leave room for the turn, staying on the road and away from
            // loading bays. Never change the part already under the wheels.
            let open = |i: &usize| {
                let f = field(self.spots[*i]);
                road(world, f) && !world.road_closed(f[0], f[1]) && (self.stop == 0 || *i != self.stop)
            };
            let start = (first.max(a.saturating_sub(12))..=a).rev().take_while(open).last();
            let finish = (b..self.len().min(b + 13)).take_while(open).last();
            let (Some(start), Some(finish)) = (start, finish) else { continue };
            let (from, to) = (field(self.spots[start]), field(self.spots[finish]));
            let far = ways::flood(world, to, ways::FAR - 1);
            let Some(way) = ways::route(world, &far, from) else { continue };
            if way.len() < 2 { continue; }
            let Some(bypass) = self.bypass(world, &way, start, self.spots[finish], body) else { continue };
            let last = start + bypass.len() - 1;
            self.spots.splice(start..=finish, bypass);
            changes.push((start, finish, last));
            self.fields.extend(way);
        }
        if !changes.is_empty() {
            self.stop = moved_step(self.stop, &changes);
            self.remeasure(world, body);
        }
        changes
    }
}

impl Grid {
    pub(super) fn closed(&self, cell: u16) -> bool {
        !self.closed.is_empty() && self.closed.contains(&field_of(cell))
    }

    pub(super) fn before_works(&self, m: &Mover, path: &Path, to: usize) -> usize {
        let mut end = m.upto;
        for i in m.upto + 1..=to {
            if self.free(m, path.cells(i)).is_err() {
                break;
            }
            end = i;
        }
        end
    }
}

impl Street {
    /// A reservation can extend several fields ahead across a junction.
    /// Take it back before the barriers go up. A vehicle already straddling
    /// the work site may clear it.
    pub(super) fn roadworks(&mut self, world: &World) {
        if self.grid.closed.is_empty() && world.roadworks().next().is_none() {
            return;
        }
        // A newly built bridge may have opened a detour even while the
        // barriers are in exactly the same place.
        self.grid.closed = world.roadworks().collect();
        for m in &mut self.movers {
            m.wait = 0.0;
            m.by = NOBODY;
            let Some(old) = &m.path else { continue };
            if old.walk || !old.fields.iter().any(|f| self.grid.closed.contains(f)) {
                continue;
            }
            let now = (m.way / GAP) as usize;
            m.upto = (now + usize::from(m.way > now as f32 * GAP + 0.001)).min(m.upto);
            self.grid.hold(m);
            let Some(path) = &mut m.path else { continue };
            let drive = Rc::make_mut(path);
            // Start the circular timetable under the bus. Even works behind
            // it must be bypassed before it completes another lap.
            let shift = if drive.round { now } else { 0 };
            if shift != 0 {
                drive.spots.rotate_left(shift);
                m.way -= shift as f32 * GAP;
                m.upto -= shift;
            }
            let old_len = drive.len();
            let first = m.upto;
            if let Some(cart) = Self::cart(world, &m.who).filter(|c| m.errand.as_ref().is_some_and(|e| e.other == c.other)) {
                if drive.new_gate(world, first, m.body, m.who, cart) {
                    continue;
                }
            }
            let changes = drive.divert(world, first, m.body);
            if changes.is_empty() {
                drive.spots.rotate_right(shift);
                m.way += shift as f32 * GAP;
                m.upto += shift;
                continue;
            }
            match m.who {
                Who::Bus(_) => {
                    for hand in &mut self.hands {
                        hand.divert(m.id, shift, old_len, &changes);
                    }
                }
                Who::Farm(yard) => {
                    if let Some(t) = self.tractors.iter_mut().find(|t| t.yard == yard) {
                        t.divert(path.clone(), &changes);
                    }
                }
                _ => {}
            }
        }
    }
}
