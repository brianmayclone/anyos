//! Finds everything that moves in the last picture, corner by corner.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::math::V3;
use crate::mesh::FLOATS_PER_VERTEX;

/// Numbers of a corner: its old place, and 1 if that is known.
pub const EACH: usize = 4;

/// Who a run of triangles belongs to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Whose {
    /// It lies still, whatever comes and goes beside it.
    Still,
    /// All of one kind, known as long as there are as many corners.
    Group(u8),
    Creature(u32),
    Person(u32),
    Car(u32),
    Body(u32),
    Thing(u32),
    Cell(u8, [i32; 3]),
}

/// Beginnings of the runs in the list of what moves.
pub type Marks = Vec<(Whose, usize)>;

/// The last picture.
#[derive(Default)]
pub struct Past {
    runs: BTreeMap<Whose, [usize; 2]>,
    places: Vec<V3>,
    pub was: Vec<f32>,
}

impl Past {
    /// Find every corner in the last picture, then keep these for the next.
    pub fn follow(&mut self, vertices: &[f32], marks: &Marks) {
        let count = vertices.len() / FLOATS_PER_VERTEX;
        let places: Vec<V3> = vertices.chunks_exact(FLOATS_PER_VERTEX).map(|v| [v[0], v[1], v[2]]).collect();
        self.was.clear();
        self.was.resize(count * EACH, 0.0);
        let mut runs = BTreeMap::new();
        for (i, &(whose, from)) in marks.iter().enumerate() {
            let from = from / FLOATS_PER_VERTEX;
            let to = marks.get(i + 1).map_or(count, |m| m.1 / FLOATS_PER_VERTEX);
            if from >= to {
                continue;
            }
            let old = match self.runs.get(&whose) {
                _ if whose == Whose::Still => Some(&places[from..to]),
                Some(&[a, b]) if b - a == to - from => Some(&self.places[a..b]),
                _ => None,
            };
            for (was, p) in self.was[from * EACH..to * EACH].chunks_exact_mut(EACH).zip(old.unwrap_or_default()) {
                was.copy_from_slice(&[p[0], p[1], p[2], 1.0]);
            }
            runs.insert(whose, [from, to]);
        }
        (self.runs, self.places) = (runs, places);
    }
}
