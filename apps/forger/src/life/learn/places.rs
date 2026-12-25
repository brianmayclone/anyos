//! Places where something hurt. Ways lead around them for a while.

use alloc::vec::Vec;

use crate::physics::Cell;

/// Seconds until a place is forgotten.
const LASTS: f32 = 1200.0;
const MOST: usize = 24;
const WIDE: i32 = 2;
/// What a step there costs, a normal one is 10.
const PRICE: u32 = 90;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Places {
    pub list: Vec<(Cell, f32)>,
}

impl Places {
    pub fn hurt(&mut self, at: Cell) {
        self.list.retain(|(c, _)| !close(*c, at, 1));
        if self.list.len() >= MOST {
            self.list.remove(0);
        }
        self.list.push((at, LASTS));
    }

    pub fn fade(&mut self, dt: f32) {
        self.list.iter_mut().for_each(|p| p.1 -= dt);
        self.list.retain(|p| p.1 > 0.0);
    }

    pub fn cells(&self) -> Vec<Cell> {
        self.list.iter().map(|p| p.0).collect()
    }
}

fn close(a: Cell, b: Cell, wide: i32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= wide)
}

pub fn price(shuns: &[Cell], at: Cell) -> u32 {
    if shuns.iter().any(|c| close(*c, at, WIDE)) { PRICE } else { 0 }
}
