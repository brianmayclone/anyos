//! Ice on rivers and lakes. It grows from the shallows outwards, and deep
//! water takes longest. The date and the depth alone tell how thick it is, so
//! everybody in a game walks on the same ice. Only holes are remembered: those
//! somebody broke or cut, until they have frozen over again.

use alloc::vec::Vec;

use super::{World, SEA_LEVEL};
use crate::block;
use crate::math::{add, cell, floor, scale, sqrt, V3};

/// Centimetres deep water is behind the shallows, and the blocks that count.
pub const BEHIND: f32 = 17.6;
const DEEP: i32 = 8;
/// Below this ice breaks at once under somebody, from the other on it is safe.
pub const CARRIES: f32 = 4.0;
pub const SAFE: f32 = 8.0;
/// Ice that holds a ship fast.
pub const LOCKS: f32 = 10.0;
/// Less is only a skin nobody can feel.
const SKIN: f32 = 0.6;
/// Centimetres per second that open water in a hole freezes in deep winter.
const HEALS: f32 = 0.05;
const MOST: usize = 96;
/// How deep somebody may be in the water and still get on the ice.
const CLIMB: f32 = 0.95;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hole {
    pub at: [f32; 2],
    pub wide: f32,
    /// How thick it has frozen over since.
    pub cm: f32,
}

/// Cracks below somebody. The ice gives way at 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Strain {
    pub person: u32,
    pub at: [f32; 2],
    pub by: f32,
}

#[derive(Default)]
pub struct Ice {
    /// Centimetres over shallow water, 0 for none anywhere.
    pub grown: f32,
    pub holes: Vec<Hole>,
    pub strains: Vec<Strain>,
    /// Counts what guests and the picture have to learn of.
    pub changes: u32,
    /// Counts holes, for those who listen.
    pub breaks: u32,
}

fn far(a: [f32; 2], b: [f32; 2]) -> f32 {
    sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]))
}

impl Ice {
    /// How much of the waves ice takes away.
    pub fn calms(&self) -> f32 {
        (self.grown / (BEHIND + CARRIES)).clamp(0.0, 1.0)
    }

    fn in_hole(&self, at: [f32; 2]) -> Option<f32> {
        self.holes.iter().filter(|h| far(h.at, at) < h.wide).map(|h| h.cm).reduce(f32::min)
    }

    /// Make a hole. One more at the same place only widens it.
    pub fn open(&mut self, at: [f32; 2], wide: f32) {
        self.changes += 1;
        self.breaks += 1;
        if let Some(old) = self.holes.iter_mut().find(|h| far(h.at, at) < 0.6) {
            (old.wide, old.cm) = (old.wide.max(wide), 0.0);
            return;
        }
        if self.holes.len() >= MOST {
            self.holes.remove(0);
        }
        self.holes.push(Hole { at, wide, cm: 0.0 });
    }

    /// Take over the season. `cold` is 1 in deep winter.
    pub fn follow(&mut self, grown: f32, cold: f32, dt: f32) {
        self.grown = grown;
        let before = self.holes.len();
        for hole in &mut self.holes {
            hole.cm += HEALS * cold * dt;
        }
        self.holes.retain(|h| grown > 0.0 && h.cm < grown);
        if self.holes.len() != before {
            self.changes += 1;
        }
    }

    /// Carry everybody who stands on it, or not. Whoever hosts asks for this.
    pub fn bear(&mut self, world: &World, people: &[(u32, V3)], dt: f32) {
        self.strains.retain(|s| people.iter().any(|p| p.0 == s.person));
        if self.grown <= 0.0 {
            self.strains.clear();
            return;
        }
        for &(person, pos) in people {
            let at = [pos[0], pos[2]];
            let stands = (pos[1] - world.level()).abs() < 0.12;
            let cm = if stands { self.thick(world, at[0], at[1]) } else { 0.0 };
            let old = self.strains.iter().position(|s| s.person == person);
            let was = old.map_or(0.0, |i| self.strains[i].by);
            // New ice below the feet has not suffered yet.
            let walked = old.map_or(0.0, |i| far(self.strains[i].at, at));
            let rate = match cm {
                cm if cm < SKIN => -1.0,
                cm if cm < CARRIES => 9.0,
                cm if cm < SAFE => 0.08 + 0.5 * (SAFE - cm) / (SAFE - CARRIES),
                _ => -0.5,
            };
            let mut by = (was - walked * 0.16 + rate * dt).max(0.0);
            if by >= 1.0 {
                self.open(at, 1.25);
                by = 0.0;
            }
            if floor(by * 8.0) != floor(was * 8.0) {
                self.changes += 1;
            }
            let now = Strain { person, at, by };
            match old {
                Some(i) if by > 0.0 => self.strains[i] = now,
                Some(i) => {
                    self.strains.swap_remove(i);
                }
                None if by > 0.0 => self.strains.push(now),
                None => {}
            }
        }
    }

    /// Centimetres of ice at a place, 0 where there is none.
    pub fn thick(&self, world: &World, x: f32, z: f32) -> f32 {
        if self.grown <= 0.0 {
            return 0.0;
        }
        let [cx, _, cz] = cell([x, 0.0, z]);
        if world.get_block(cx, SEA_LEVEL, cz) != block::WATER || world.get_block(cx, SEA_LEVEL + 1, cz) != block::AIR {
            return 0.0;
        }
        let cm = self.grown - BEHIND * world.fathom(x, z, DEEP) / DEEP as f32;
        self.in_hole([x, z]).map_or(cm, |new| new.min(cm)).max(0.0)
    }
}

/// Seconds to cut a hole.
pub fn cutting(cm: f32, pick: bool) -> f32 {
    (0.4 + cm * 0.09) * if pick { 0.5 } else { 1.0 }
}

impl World {
    /// Height of rivers and lakes now.
    pub fn level(&self) -> f32 {
        (SEA_LEVEL + 1) as f32 + self.rise
    }

    /// Centimetres of ice at a place.
    pub fn frozen(&self, x: f32, z: f32) -> f32 {
        self.ice.thick(self, x, z)
    }

    /// The ice somebody can stand on here, or get on from a hole.
    pub fn ice_floor(&self, [x, y, z]: V3) -> Option<f32> {
        let up = y - self.level();
        ((-CLIMB..1.2).contains(&up) && self.frozen(x, z) >= SKIN).then(|| self.level())
    }

    /// The lower side of the ice over somebody who dives.
    pub fn ice_lid(&self, [x, y, z]: V3) -> Option<f32> {
        if y - self.level() >= -CLIMB {
            return None;
        }
        let cm = self.frozen(x, z);
        (cm >= CARRIES).then(|| self.level() - cm * 0.01)
    }

    /// The cell of the ice somebody looks at, nearer than `before`.
    pub fn ice_ahead(&self, eye: V3, way: V3, before: f32) -> Option<[i32; 3]> {
        let far = if way[1].abs() > 0.001 { (self.level() - eye[1]) / way[1] } else { -1.0 };
        let at = add(eye, scale(way, far));
        ((0.0..before).contains(&far) && self.frozen(at[0], at[2]) >= SKIN).then(|| {
            let [x, _, z] = cell(at);
            [x, SEA_LEVEL, z]
        })
    }

    /// Seconds to cut through the ice of a cell, `None` without any.
    pub fn ice_time(&self, [x, y, z]: [i32; 3], pick: bool) -> Option<f32> {
        let cm = if y == SEA_LEVEL { self.frozen(x as f32 + 0.5, z as f32 + 0.5) } else { 0.0 };
        (cm >= SKIN).then(|| cutting(cm, pick))
    }
}
