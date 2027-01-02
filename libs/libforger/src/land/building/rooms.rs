//! Furnish from the plan, so a change of paint or stock never moves a bed
//! or a shopkeeper's counter. North is the entrance side of the building.
use crate::block::{self, Id};
use alloc::vec::Vec;

const STOREY: i32 = 5;

fn residence(floor: i32, floors: i32) -> bool {
    floors == 1 || floor > floors / 3
}

/// Feet of the beds. The pillow is one cell further out, along the facade.
/// The two suites at the back need an aisle beyond the lift landing.
fn sleepers([w, d]: [i32; 2], floors: i32) -> impl Iterator<Item = [i32; 2]> {
    let (x, z) = (w - 2, d - 1);
    let house = floors < 4;
    let count = if house {
        1
    } else if d >= 9 {
        4
    } else {
        2
    };
    [[x, if house { z } else { -z }], [-x, -z], [x, z], [-x, z]]
        .into_iter()
        .take(count)
}

fn counter_depth(d: i32) -> i32 {
    if d >= 9 {
        3 - d
    } else {
        1 - d
    }
}

/// A customer can approach from the central lobby. Small houses keep the
/// western half free for stairs, with room for one shop on the east.
fn tills([_, d]: [i32; 2], floors: i32) -> impl Iterator<Item = [i32; 2]> {
    let depth = counter_depth(d);
    [[if floors < 4 { 2 } else { 3 }, depth], [-3, depth]]
        .into_iter()
        .take(if floors < 4 { 1 } else { 2 })
}

pub(super) fn beds(size: [i32; 2], floor: i32, floors: i32) -> Vec<[i32; 3]> {
    if !(0..floors).contains(&floor) || !residence(floor, floors) {
        return Vec::new();
    }
    sleepers(size, floors)
        .map(|[u, v]| [u, floor * STOREY + 1, v])
        .collect()
}

pub(super) fn counters(size: [i32; 2], floor: i32, floors: i32) -> Vec<[i32; 3]> {
    if floor != 0 || floors < 1 {
        return Vec::new();
    }
    tills(size, floors).map(|[u, v]| [u, 1, v]).collect()
}

fn facing(item: Id, direction: u8, second: bool) -> Id {
    block::set_cell(block::Set {
        item,
        direction,
        second,
        open: false,
    })
}

/// The two sides of the entrance have different coloured transoms. The
/// centre of each joined tabletop is the address used by the shopkeeper.
/// Leave a full aisle from the doorway to the customer side of the desk.
fn shop([u, h, v]: [i32; 3], [w, d]: [i32; 2], tower: bool, seed: u32) -> Option<Id> {
    let a = u.abs();

    let tint = [block::AMBER_GLASS, block::GREEN_GLASS, block::RED_GLASS];
    let colour = tint[(seed % 3 + (u > 0) as u32) as usize % 3];
    let depth = counter_depth(d);
    let last = if tower { 4 } else { 3 };
    if v == depth && (2..=last).contains(&a) {
        return match h {
            1 => Some(block::TABLE),
            4 => Some(if a == 2 || a == last {
                block::WOOD_PLANKS
            } else {
                colour
            }),
            _ => None,
        };
    }
    if d >= 9 && v == depth + 1 && a == last && h == 1 {
        return Some(facing(block::CHAIR, 0, false));
    }

    // Bookcases flank low glass showcases. Keep the entrance end of each
    // shop window clear so that the street still sees the counter.
    if v == 1 - d && a > last {
        if a == w - 1 {
            return (h <= 2).then(|| facing(block::SHELF, 0, false));
        }
        if a > last + 1 {
            return match h {
                1 => Some(block::SANDSTONE),
                2 => Some(if a % 3 == 0 { colour } else { block::GLASS }),
                _ => None,
            };
        }
    }
    if !tower && u == w - 1 && v == -1 {
        return (h <= 2).then(|| facing(block::SHELF, 1, false));
    }
    // Turn the east shop counter towards the entrance to form an L.
    // The clerk looks west into the central aisle. Keep the opposite
    // side of the till (depth + 1) accessible from that aisle.
    if tower && d >= 9 {
        match (u, v + d, h) {
            (2, 1, 1) => return Some(block::WOOD_PLANKS),
            (2, 1, 2) => return Some(colour),
            (2, 2, 1) => return Some(block::TABLE),
            (3, 2, 1) => return Some(facing(block::CHAIR, 3, false)),
            (4, 1, 1 | 2) => return Some(facing(block::SHELF, 2, false)),
            _ => {}
        }
        if v == d - 1 && a == 2 && h <= 2 {
            return Some(facing(block::SHELF, 2, false));
        }
    }
    None
}

pub(super) fn room([u, up, v]: [i32; 3], [w, d]: [i32; 2], floors: i32, seed: u32) -> Option<Id> {
    let (floor, h) = (up / STOREY, up % STOREY);
    let tower = floors >= 4;
    let a = u.abs();
    // Two cross passages join the stairs and the two side aisles. Even a
    // tower that narrows to thirteen cells keeps a path around the core.
    if tower {
        if v == -4 || v == 5 || ((-3..=4).contains(&v) && a <= 5) {
            return None;
        }
    } else if u <= 0 {
        return None;
    }
    if floor == 0 && a <= 1 && v < 5 {
        return None;
    }
    let home = residence(floor, floors);
    if h == 1 && home {
        for [x, z] in sleepers([w, d], floors) {
            if v == z && (u == x || u == x + x.signum()) {
                return Some(facing(block::BED, if x > 0 { 1 } else { 3 }, u != x));
            }
            if w >= 5 && v == z && u == x - x.signum() {
                // A bedside table or bookcase, always against the wall so
                // the row in front of the bed stays free.
                let suite = (u > 0) as u32 + 2 * (v > 0) as u32;
                return Some(match (seed.rotate_right(floor as u32) ^ suite) % 3 {
                    0 => block::TABLE,
                    1 => facing(block::SHELF, if v < 0 { 0 } else { 2 }, false),
                    _ => block::WOOD_PLANKS,
                });
            }
        }
    }
    // Alternate clear and timber office screens. Leave two cells clear
    // across the threshold and a full row beside every sleeping place.
    let screen = |door: bool| {
        if door && h <= 3 {
            None
        } else if !home && (2..=3).contains(&h) {
            Some(block::GLASS)
        } else {
            Some(block::WOOD_PLANKS)
        }
    };
    if tower && floor > 0 && d >= 9 {
        if v < -4 || v > 5 {
            if a == 2 {
                return screen(false);
            }
            if a > 2 && (v == -5 || v == 6 && d >= 10) {
                return screen(a == 3 || a == 4);
            }
        }
    } else if !tower && home && v == 1 {
        return screen(u == 1 || u == 2);
    }
    // Shelving at the display windows and a bank of work tables in
    // offices. Aisles at u = ±5 and v = -4, 5 always stay clear.
    let shelves = |way| (h <= 2).then(|| facing(block::SHELF, way, false));
    if floor == 0 {
        if let Some(id) = shop([u, h, v], [w, d], tower, seed) {
            return Some(id);
        }
    }
    if tower && a > 5 && (-3..=4).contains(&v) {
        if v == 0 && floor > 0 {
            return screen(a <= 7);
        }
        if a == w - 1 && (v == -2 || v == 3) {
            return shelves(if u > 0 { 1 } else { 3 });
        }
        if h == 1 && a == 6 && w >= 9 {
            return match v {
                -2 | 3 => Some(block::TABLE),
                -1 => Some(facing(block::CHAIR, 0, false)),
                2 => Some(facing(block::CHAIR, 2, false)),
                _ => None,
            };
        }
    }
    let desk = if tower { 3 } else { 2 };
    if !home && floor > 0 {
        if h == 1 && v == 1 - d && (desk..=desk + 1).contains(&a) {
            return Some(block::TABLE);
        }
        if h == 1 && v == 2 - d && (!tower || d >= 9) && a == desk {
            return Some(facing(block::CHAIR, 0, false));
        }
        if v == 1 - d && a == w - 1 && a > desk + 1 {
            return shelves(0);
        }
    }
    if home && a == w - 1 && d >= 9 && v == 3 - d {
        return shelves(if u > 0 { 1 } else { 3 });
    }
    if !tower && h == 1 && u == w - 1 && v == 0 {
        return Some(if (seed ^ floor as u32) & 1 == 0 {
            block::TABLE
        } else {
            facing(block::CHAIR, 3, false)
        });
    }
    None
}
