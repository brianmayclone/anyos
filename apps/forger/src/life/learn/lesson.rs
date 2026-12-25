//! Buildings somebody has watched, to be built again elsewhere.

use alloc::vec::Vec;

use crate::math::V3;
use crate::physics::rail::AHEAD;
use crate::physics::Cell;

/// Fewer blocks are no building.
pub const ENOUGH: usize = 6;
pub const MOST: usize = 800;
/// Blocks further from all others begin something new.
const APART: i32 = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub at: Cell,
    /// The material, and the side it was put down towards.
    pub id: crate::block::Id,
    pub side: u8,
}

/// Parts in the order they came.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Lesson {
    pub parts: Vec<Part>,
    /// Where the builder looked at the end.
    pub faces: u8,
}

/// The side a level way goes to.
pub fn aim(way: V3) -> u8 {
    let along = |d: usize| way[0] * AHEAD[d][0] as f32 + way[2] * AHEAD[d][2] as f32;
    (0..4).max_by(|&a, &b| along(a).total_cmp(&along(b))).unwrap_or(0) as u8
}

impl Lesson {
    pub fn bounds(&self) -> Option<(Cell, Cell)> {
        let first = self.parts.first()?.at;
        Some(self.parts.iter().fold((first, first), |(low, high), p| {
            (core::array::from_fn(|i| low[i].min(p.at[i])), core::array::from_fn(|i| high[i].max(p.at[i])))
        }))
    }

    /// The same around its middle with the lowest layer at zero, as if the
    /// builder had looked towards `faces`.
    pub fn facing(&self, faces: u8) -> Self {
        let Some((low, high)) = self.bounds() else { return self.clone() };
        let (mx, mz) = ((low[0] + high[0]).div_euclid(2), (low[2] + high[2]).div_euclid(2));
        let quarters = (faces + 4 - self.faces % 4) % 4;
        let parts = self.parts.iter().map(|p| {
            let (mut x, mut z) = (p.at[0] - mx, p.at[2] - mz);
            (0..quarters).for_each(|_| (x, z) = (-z, x));
            Part { at: [x, p.at[1] - low[1], z], side: (p.side + quarters) % 4, ..*p }
        });
        Self { parts: parts.collect(), faces }
    }
}

/// The building that grows right now, and the one before it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Watch {
    pub now: Lesson,
    pub before: Lesson,
}

impl Watch {
    /// True when there is just enough to call it a building.
    pub fn put(&mut self, part: Part, faces: u8) -> bool {
        let near = |p: &Part| (0..3).all(|i| (p.at[i] - part.at[i]).abs() <= APART);
        if !self.now.parts.iter().any(near) {
            let done = core::mem::take(&mut self.now);
            if done.parts.len() >= ENOUGH {
                self.before = done;
            }
        }
        self.now.parts.retain(|p| p.at != part.at);
        if self.now.parts.len() >= MOST {
            return false;
        }
        self.now.parts.push(part);
        self.now.faces = faces;
        self.now.parts.len() == ENOUGH
    }

    pub fn dug(&mut self, at: Cell) {
        self.now.parts.retain(|p| p.at != at);
    }

    /// What it would build if it were asked to.
    pub fn lesson(&self) -> Option<&Lesson> {
        [&self.now, &self.before].into_iter().find(|l| l.parts.len() >= ENOUGH)
    }
}
