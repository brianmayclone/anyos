//! A small house as a list of blocks: walls, a gable roof two blocks thick,
//! a door, windows, a bed and light. Whoever looks for homes finds one.

use alloc::vec::Vec;

use crate::block::{self, Id, Set};

type Cell = [i32; 3];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cabin {
    /// In the floor, below the middle of the room.
    pub middle: Cell,
    /// Level direction the door looks to.
    pub out: [i32; 2],
    /// Half of the length beside the door, and from the door to the back.
    pub half: [i32; 2],
    /// Walls and roof.
    pub stuff: [Id; 2],
}

/// Height of the walls.
const TALL: i32 = 3;

/// 0 is north, 1 east, 2 south and 3 west.
fn direction([x, z]: [i32; 2]) -> u8 {
    if z < 0 { 0 } else if x > 0 { 1 } else if z > 0 { 2 } else { 3 }
}

impl Cabin {
    /// Steps beside the door, to the back and up, from the middle.
    pub fn at(&self, beside: i32, back: i32, up: i32) -> Cell {
        let ([x, y, z], [ox, oz]) = (self.middle, self.out);
        [x - oz * beside - ox * back, y + up, z + ox * beside - oz * back]
    }

    /// The columns right around it.
    pub fn ring(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        let [w, d] = self.half.map(|h| h + 1);
        let all = (-w..=w).flat_map(move |a| (-d..=d).map(move |b| (a, b)));
        all.filter(move |(a, b)| a.abs() == w || b.abs() == d).map(|(a, b)| self.at(a, b, 0)).map(|c| [c[0], c[2]])
    }

    /// Door, bed and light, which water takes first.
    pub fn inside(&self) -> [(Cell, Id); 5] {
        let [_, d] = self.half;
        let part = |item, way, second| block::set_cell(Set { item, direction: direction(way), second, open: false });
        let side = [-self.out[1], self.out[0]];
        [
            (self.at(0, -d, 1), part(block::DOOR, self.out, false)),
            (self.at(0, -d, 2), part(block::DOOR, self.out, true)),
            (self.at(0, d - 1, 1), part(block::BED, side, false)),
            (self.at(1, d - 1, 1), part(block::BED, side, true)),
            (self.at(-1, d - 1, 1), block::TORCH),
        ]
    }

    /// Air for whatever grows or rises where it will stand.
    pub fn clear(&self) -> Vec<(Cell, Id)> {
        let ([w, d], mine) = (self.half.map(|h| h + 1), self.cells(0));
        let all = (-w..=w).flat_map(|a| (-d - 1..=d).flat_map(move |b| (1..=TALL + w + 4).map(move |y| (a, b, y))));
        all.map(|(a, b, y)| (self.at(a, b, y), block::AIR)).filter(|c| mine.iter().all(|m| m.0 != c.0)).collect()
    }

    /// Everything of it. The foundation reaches `deep` blocks down.
    pub fn cells(&self, deep: i32) -> Vec<(Cell, Id)> {
        let ([w, d], [wall, roof]) = (self.half, self.stuff);
        let mut all = Vec::new();
        // The gable looks to the door.
        let ridge = TALL + w + 1;
        for (a, b) in (-w - 1..=w + 1).flat_map(|a| (-d - 1..=d + 1).map(move |b| (a, b))) {
            let (inside, edge) = (a.abs() <= w && b.abs() <= d, a.abs() == w || b.abs() == d);
            let top = ridge - a.abs();
            if inside {
                (1..=deep).for_each(|n| all.push((self.at(a, b, -n), block::COBBLESTONE)));
                all.push((self.at(a, b, 0), if edge { block::COBBLESTONE } else { block::WOOD_PLANKS }));
                for y in 1..top - 1 {
                    let window = y == 2 && (a.abs() == w && b == 0 || b.abs() == d && a.abs() == w - 1 && w > 2) || y == TALL + 1 && b.abs() == d && a == 0;
                    let id = match () {
                        _ if !edge => block::AIR,
                        _ if a.abs() == w && b.abs() == d => block::WOOD_LOG,
                        _ if window => block::GLASS,
                        _ => wall,
                    };
                    all.push((self.at(a, b, y), id));
                }
                all.push((self.at(a, b, top - 1), roof));
            }
            all.push((self.at(a, b, top), roof));
        }
        let set = self.inside();
        all.retain(|(c, _)| set.iter().all(|s| s.0 != *c));
        all.extend(set);
        // A step, and room to open the door.
        all.push((self.at(0, -d - 1, 0), block::COBBLESTONE));
        (1..=2).for_each(|y| all.push((self.at(0, -d - 1, y), block::AIR)));
        all
    }
}
