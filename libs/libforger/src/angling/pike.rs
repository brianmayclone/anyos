//! A pike waits in deep water and makes short runs into a shoal.
//! Only the host chooses a hiding place. Guests see the same burst in the
//! velocity that is already sent with every fish.

use super::{wet, Kind};
use crate::block;
use crate::math::*;
use crate::world::World;

pub(super) fn quiet(world: &World, p: V3) -> bool {
    let [x, _, z] = cell(p);
    world.lines.cove().is_some_and(|c| c.quiet(x, z))
}

/// A submerged shelf in a lake at least five deep. Test the surrounding
/// sheet once at settlement, never on every frame of the chase.
pub(super) fn cover(world: &World, pos: V3) -> Option<V3> {
    let [x, y, z] = cell(pos);
    if quiet(world, pos) || length(world.current(x, z)) > 0.0 {
        return None;
    }
    let top = crate::angling::surface(world, pos)? as i32;
    let bed = (0..y).rev().find(|&k| world.get_block(x, k, z) != block::WATER)?;
    if top - bed - 1 < 5 || !world.is_solid(x, bed, z) || world.is_solid(x, top, z) {
        return None;
    }
    for i in -8..=8 {
        for j in -8..=8 {
            if world.get_block(x + i, top - 1, z + j) != block::WATER {
                return None;
            }
        }
    }
    // Hide against the bed or, in deeper lakes, in the dark just below
    // the shoals. Even a surface fish must be within one dash.
    let height = (bed as f32 + 1.55).max(top as f32 - 4.5);
    Some([x as f32 + 0.5, height, z as f32 + 0.5])
}

#[derive(Clone, Debug)]
pub(super) struct Ambush {
    home: V3,
    wait: f32,
    run: f32,
    course: V3,
    closest: f32,
    stalled: f32,
}

impl Ambush {
    pub fn new(home: V3) -> Self {
        Self { home, wait: 0.8, run: 0.0, course: [0.0; 3], closest: f32::MAX, stalled: 0.0 }
    }

    pub fn stop(&mut self) {
        self.run = 0.0;
        self.wait = 4.0;
        self.closest = f32::MAX;
    }

    pub fn chase(&mut self, world: &World, pos: V3, all: &[(u32, Kind, V3, V3, bool)], dt: f32) -> Option<V3> {
        let back = sub(self.home, pos);
        let gap = length(back);
        if self.run <= 0.0 && gap < 0.4 {
            self.closest = f32::MAX;
            self.wait -= dt;
            if self.wait <= 0.0 {
                // Commit to one straight dash. A fish that turns can escape.
                self.wait = 0.3;
                let mut best = 5.5;
                for &(_, _, prey, _, small) in all {
                    if !small {
                        continue;
                    }
                    let way = sub(prey, pos);
                    let d = length(way);
                    if d < 1.0 || d >= best || quiet(world, prey) {
                        continue;
                    }
                    if (1..=12).all(|i| {
                        let at = add(pos, scale(way, i as f32 / 12.0));
                        wet(world, at) && !quiet(world, at)
                    }) {
                        best = d;
                        self.course = scale(way, 7.0 / d);
                        self.run = d / 7.0;
                        self.wait = 4.0;
                    }
                }
            }
        }
        if self.run > 0.0 {
            self.run -= dt;
            return Some(self.course);
        }
        // Steer around obstacles on the return. If the old shelter is
        // sealed off, settle again here or resume ordinary swimming.
        if gap >= 0.4 && gap + 0.1 < self.closest {
            self.closest = gap;
            self.stalled = 0.0;
        } else if gap >= 0.4 {
            self.stalled += dt;
            if self.stalled > 2.0 {
                *self = Self::new(cover(world, pos)?);
                return Some([0.0; 3]);
            }
        }
        let way = scale(back, 1.0 / gap.max(0.7));
        Some(super::open(world, pos, way, gap.min(0.75)).unwrap_or([0.0; 3]))
    }
}
