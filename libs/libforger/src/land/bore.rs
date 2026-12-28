//! Tunnels as whoever draws or walks them needs them: where they run
//! straight, and where they come out of the hill.

use super::{Leg, Lines, Way};

/// A column above, in or beside a tunnel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bore {
    /// Steps along the line, and blocks beside it.
    pub step: i32,
    pub beside: i32,
    /// Highest block below the rails.
    pub y: i32,
    /// Direction of the next step: north, east, south, west.
    pub ahead: usize,
    /// Whether the tunnel goes on as it is, behind and ahead.
    pub goes_on: [bool; 2],
    /// Whether the hill ends there, behind and ahead.
    pub mouth: [bool; 2],
    /// It has come down here.
    pub fallen: bool,
}

impl Leg {
    fn bore(&self, step: i32, beside: i32) -> Option<Bore> {
        let bed = |s: i32| self.beds.get(usize::try_from(s).ok()?).copied();
        let (y, way) = bed(step)?;
        let ahead = self.ahead(step);
        let straight = |s: i32| self.ahead(s) == ahead && self.ahead(s - 1) == ahead;
        if way != Way::Tunnel || !straight(step) {
            return None;
        }
        let sides = [step - 1, step + 1];
        Some(Bore {
            step,
            beside,
            y: y as i32,
            ahead,
            goes_on: sides.map(|s| bed(s) == Some((y, way)) && straight(s)),
            mouth: sides.map(|s| bed(s).is_some_and(|b| b.1 != Way::Tunnel) && straight(s)),
            fallen: self.buried.contains(&step),
        })
    }
}

impl Lines {
    /// The tunnel at a column, where it runs straight.
    pub fn bore(&self, x: i32, z: i32) -> Option<Bore> {
        let leg = self.leg(x, z)?;
        let (step, beside) = leg.nearest(x, z)?;
        leg.bore(step, beside)
    }

    /// Which of the four columns around a corner of the land are in a hill
    /// that ends right there at the mouth of a tunnel. `None` elsewhere.
    pub fn face(&self, x: i32, z: i32) -> Option<[bool; 4]> {
        let bores = [0, 1, 2, 3].map(|i| self.bore(x - 1 + i % 2, z - 1 + i / 2));
        let inside = bores.map(|b| b.is_some());
        let ends = bores.iter().flatten().all(|b| b.mouth != [false; 2]);
        // Two beside each other, not two across.
        let pair = matches!(inside, [true, true, false, false] | [false, false, true, true] | [true, false, true, false] | [false, true, false, true]);
        (pair && ends).then_some(inside)
    }
}
