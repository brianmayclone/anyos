//! What the tractor and the steam roller do: one looks after the fields, the
//! other makes roads hard and flat.

use alloc::vec::Vec;

use super::island::{place, Field};
use super::kinds::Kind;
use super::world::World;

/// How far a tractor drives and how many fields it looks after.
pub const FAR: i32 = 10;
pub const FIELDS: usize = 6;

fn gap(a: i32, la: i32, b: i32, lb: i32) -> i32 {
    (b - a - la).max(a - b - lb).max(0)
}

impl World {
    /// Give every field to the first tractor near it that has time.
    pub(super) fn share_fields(&mut self) {
        let near = |w: &World, yard: u16, acre: u16| {
            let (Some(a), Some(b)) = (w.building(yard), w.building(acre)) else { return false };
            let ([aw, ah], [bw, bh]) = (a.size(), b.size());
            gap(a.x, aw, b.x, bw).max(gap(a.y, ah, b.y, bh)) <= FAR
        };
        let list = |w: &World, kind: Kind| -> Vec<u16> { w.all().filter(|(_, b)| b.kind == kind).map(|(n, _)| n).collect() };
        let mut free = list(self, Kind::Acre);
        for yard in list(self, Kind::TractorYard) {
            let mut mine: Vec<u16> = free.iter().copied().filter(|a| near(self, yard, *a)).collect();
            mine.truncate(FIELDS);
            free.retain(|a| !mine.contains(a));
            for a in &mine {
                if let Some(b) = self.building_mut(*a) {
                    b.near = alloc::vec![yard];
                }
            }
            if let Some(b) = self.building_mut(yard) {
                b.near = mine;
            }
        }
        for a in free {
            if let Some(b) = self.building_mut(a) {
                b.near.clear();
            }
        }
    }

    /// Whether a tractor with fire below its kettle looks after this field.
    pub fn tended(&self, acre: u16) -> bool {
        self.building(acre).and_then(|b| b.near.first()).and_then(|y| self.building(*y)).is_some_and(|y| y.on && y.work.is_some())
    }

    /// The nearest field of road that this roller has not made hard yet.
    pub fn next_to_pave(&self, shed: u16) -> Option<usize> {
        let b = self.building(shed)?;
        let rough = |f: &Field| f.top.road() && !f.paved;
        self.fields.iter().enumerate().filter(|(_, f)| rough(f)).map(|(i, _)| i).min_by_key(|i| {
            let [x, y] = place(*i);
            ((x - b.x).abs() + (y - b.y).abs(), *i)
        })
    }
    pub(super) fn pave(&mut self, shed: u16) {
        if let Some(i) = self.next_to_pave(shed) {
            self.fields[i].paved = true;
            self.changed = self.changed.wrapping_add(1);
        }
    }

    /// Whether there is any use in beginning a round.
    pub(super) fn wanted(&self, n: u16) -> bool {
        let Some(b) = self.building(n) else { return false };
        match b.kind {
            Kind::Boiler | Kind::Fusion => self.net_of(n, b.kind == Kind::Fusion).is_some_and(|t| t.demand > 0),
            Kind::TractorYard => b.near.iter().any(|a| self.building(*a).is_some_and(|a| a.on)),
            Kind::Paver => self.next_to_pave(n).is_some(),
            _ => true,
        }
    }
}
