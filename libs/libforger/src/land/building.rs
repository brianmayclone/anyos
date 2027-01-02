//! A plot is sampled independently by every intersecting chunk. All locations
//! here are relative to the centre of its lobby slab, with the door at -v.
use crate::block::{self, Id};
use alloc::vec::Vec;
#[path = "building/core.rs"]
mod circulation;
#[path = "building/rooms.rs"]
mod rooms;
const STOREY: i32 = 5;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct House {
    pub half: [i32; 2],
    pub storeys: i32,
    pub wall: Id,
    pub glass: Id,
    /// First recessed floor and the width of the terrace.
    pub step: [i32; 2],
    pub bay: i32,
}

impl House {
    pub fn covers(&self, u: i32, v: i32) -> bool {
        u.abs() <= self.half[0] && v.abs() <= self.half[1]
    }
    pub fn top(&self) -> i32 {
        self.storeys * STOREY
    }
    fn size(&self, floor: i32) -> [i32; 2] {
        if floor >= self.step[0] {
            let mut size = self.half.map(|n| n - self.step[1]);
            // Narrow the upper penthouses on the longer axis, keeping
            // the stair and lift core and its approach clear.
            if self.storeys > 16 && floor >= self.storeys - 3 && self.bay == 4 {
                let axis = usize::from(size[1] > size[0]);
                // Limit the total setback to three cells per side.
                if size[axis] >= 8 && self.step[1] == 2 {
                    size[axis] -= 1;
                }
            }
            size
        } else {
            self.half
        }
    }
    pub fn beds(&self) -> Vec<[i32; 3]> {
        (0..self.storeys)
            .flat_map(|f| rooms::beds(self.size(f), f, self.storeys))
            .collect()
    }
    pub fn counters(&self) -> Vec<[i32; 3]> {
        rooms::counters(self.half, 0, self.storeys)
    }
    /// Minimum u and v of each platform, relative to the same lobby slab.
    pub fn lifts(&self) -> Vec<[i32; 3]> {
        let mut positions = Vec::new();
        if self.storeys >= 4 {
            positions.push([2, 0, 2]);
        }
        if self.storeys > 96 / STOREY {
            positions.push([2, self.storeys / 2 * STOREY, -1]);
        }
        positions
    }
    fn roof(&self, u: i32, v: i32, h: i32, edge: i32, seed: u32) -> Option<Id> {
        if edge == 0 && h == 1 {
            return Some(if self.storeys >= 4 {
                block::CONCRETE
            } else {
                self.wall
            });
        }
        // Leave the entire stair landing and the last lift stop open.
        if self.storeys < 4 || edge < 1 || h > 4 {
            return None;
        }
        let u = u + 1;
        let shape = super::dice(seed, self.half[0], self.half[1], 187) % 4;
        match shape {
            0 if u == 0 && v == 0 => Some(if h == 4 {
                block::RED_GLASS
            } else if h == 3 {
                block::LAMP_ON
            } else {
                block::CONCRETE
            }),
            1 if u.abs() + v.abs() <= 2 && u.abs() <= 1 && v.abs() <= 1 => {
                if h == 1 && (u == 0 || v == 0) {
                    None
                } else {
                    Some(if h == 4 {
                        block::CONCRETE
                    } else {
                        block::WOOD_PLANKS
                    })
                }
            }
            2 if edge == 1 && v < 0 && u.abs() >= 2 && h <= 2 => {
                Some(if h == 1 { block::GRASS } else { block::LEAVES })
            }
            3 if u.abs() <= 1 && v.abs() <= 1 && h <= 2 => Some(block::CONCRETE),
            _ => None,
        }
    }

    pub fn cell(&self, [u, up, v]: [i32; 3], seed: u32) -> Option<Id> {
        if up < 0 || !self.covers(u, v) {
            return None;
        }
        let floor = up / STOREY;
        let h = up % STOREY;
        let [w, d] = self.size(if h == 0 { (floor - 1).max(0) } else { floor });
        let edge = (w - u.abs()).min(d - v.abs());
        if edge < 0 {
            return None;
        }
        if up > self.top() {
            return self.roof(u, v, up - self.top(), edge, seed);
        }
        if self.storeys >= 4 {
            if let Some(id) = circulation::core(16 + u, 16 - v, up, self.storeys) {
                return Some(id);
            }
        } else if (-3..=-2).contains(&u) && (-3..=2).contains(&v) && up > 0 {
            let tread = v + 3;
            return Some(if h == tread % STOREY {
                block::WOOD_PLANKS
            } else if u == -3 && v < 2 && h == (tread + 1) % STOREY && up > tread {
                block::set_cell(block::Set {
                    item: block::LADDER,
                    direction: 2,
                    second: false,
                    open: false,
                })
            } else {
                block::AIR
            });
        }
        if h == 0 {
            if self.storeys >= 4 && edge >= 2 {
                if floor == 0 {
                    let trim = u.abs() == 2 || v == -4 || v == 5;
                    return Some(if trim { block::CLAY } else { block::SANDSTONE });
                }
                if floor == 1 {
                    return Some(block::CONCRETE);
                }
            }
            return Some(self.wall);
        }
        if edge == 0 {
            if floor == 0 && v == -d && u.abs() <= 1 {
                return Some(if h <= 3 { block::AIR } else { self.wall });
            }
            let (along, end) = if u.abs() == w { (v, d) } else { (u, w) };
            let pier = along.abs() == end || (along + end) % self.bay == 0;
            return Some(
                if pier || self.storeys < 4 && floor > 0 && (h == 1 || h == 4) {
                    self.wall
                } else {
                    self.glass
                },
            );
        }
        if self.storeys >= 4
            && floor == 0
            && h == 4
            && edge >= 2
            && matches!(u.abs(), 2 | 5)
            && matches!(v, -5 | 5)
        {
            return Some(block::LAMP_ON);
        }
        if edge == 1 && h == 4 {
            let (along, side) = if u.abs() == w - 1 { (v, u) } else { (u, v) };
            if along.rem_euclid(self.bay) == 1
                && super::dice(seed, along + 64 * floor, side, 141) % 100 < 42
            {
                return Some(block::LAMP_ON);
            }
        }
        Some(rooms::room([u, up, v], [w, d], self.storeys, seed).unwrap_or(block::AIR))
    }
}
