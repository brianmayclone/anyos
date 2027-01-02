//! The rear ladder stays in the same place through each setback.
//! The roof of each wider storey becomes the next one's terrace.
use crate::block::{self, Id, *};

pub(super) fn levels(era: u8, seed: u32) -> i32 {
    match era {
        2 => 2,
        3 => 2 + (seed & 1) as i32,
        4 => 3 + (seed & 1) as i32,
        5 => 5 + (seed % 5) as i32,
        _ => 1,
    }
}

fn front(era: u8, floor: i32) -> i32 {
    if era == 5 {
        2 + (floor / 2).min(3)
    } else {
        2
    }
}

pub(super) fn above([u, y, v]: [i32; 3], era: u8, seed: u32, home: bool) -> Option<Id> {
    let count = levels(era, seed);
    let roof = count * 5;
    let (floor, h) = (y / 5, y % 5);
    let facing = |item, direction, second| {
        set_cell(block::Set {
            item,
            direction,
            second,
            open: false,
        })
    };
    if u == -3 && v == 11 {
        return (y <= roof).then(|| facing(LADDER, 2, false));
    }
    let a = u.abs();
    let rim = match era {
        2 => BRICK,
        3 => SANDSTONE,
        4 => CONCRETE,
        _ => LIMESTONE,
    };
    if y > roof {
        if y == roof + 1
            && v >= front(era, count - 1)
            && (a == 6 || v == 12 || v == front(era, count - 1))
        {
            return Some(if era < 4 {
                FENCE
            } else if era == 5 && (u + v).rem_euclid(3) != 0 {
                LEAVES
            } else {
                GLASS
            });
        }
        return None;
    }
    let line = front(era, floor);
    let prev = if floor <= 1 { 0 } else { front(era, floor - 1) };
    if h == 0 {
        if v < prev {
            if era == 5 && line > prev && v == prev - 1 && (a == 3 || a == 5) {
                return Some(MOSS);
            }
            return None;
        }
        if y == roof && era == 5 {
            let r = u * u + (v - 8).pow(2);
            return Some(if (5..=9).contains(&r) {
                LAMP_ON
            } else if r <= 4 {
                CONCRETE
            } else if a >= 5 {
                MOSS
            } else {
                rim
            });
        }
        return Some(if v < line || a == 6 || v == 12 || v == line {
            rim
        } else {
            WOOD_PLANKS
        });
    }
    // Trailing plants hang from the next setback, clear of the doorway.
    if era == 5
        && floor + 1 < count
        && front(era, floor + 1) > line
        && v == line - 1
        && (a == 3 || a == 5)
        && h >= 4 - (a + floor) % 3
    {
        return Some(LEAVES);
    }
    if v < line {
        if v < prev {
            return None;
        }
        if h == 1 && v == prev && a > 1 {
            return Some(if era == 5 && a != 4 {
                LEAVES
            } else if era <= 3 {
                FENCE
            } else {
                GLASS
            });
        }
        return Some(AIR);
    }
    if v == line || v == 12 || a == 6 {
        if v == line && prev < line && a <= 1 && h <= 3 {
            return Some(AIR);
        }
        let bay = if seed & 4 == 0 { 3 } else { 4 };
        let post = if a == 6 {
            v == line || v == 12 || v % bay == 0
        } else {
            a == 3 && v == 12 || a % bay == 0
        };
        return Some(if post || h == 4 && era <= 3 {
            rim
        } else if h == 1 && era <= 3 {
            if era == 2 {
                BRICK
            } else {
                CLAY
            }
        } else if era >= 4 && h == 4 && (floor + u + v).rem_euclid(5) == 0 {
            AMBER_GLASS
        } else {
            GLASS
        });
    }
    // Keep two free aisles between the landing, the windows and the balcony.
    if h == 4 && a == 2 && v == 8 {
        return Some(LAMP_ON);
    }
    if home {
        if u == 4 && (10..=11).contains(&v) && h == 1 {
            return Some(facing(BED, 2, v == 11));
        }
        if v == 8 && u == -4 && h == 1 {
            return Some(TABLE);
        }
        if v == 9 && u == -4 && h == 1 {
            return Some(facing(CHAIR, 0, false));
        }
    } else {
        if v == 8 && a >= 2 && a <= 4 && h == 1 {
            return Some(TABLE);
        }
        if v == 9 && a == 3 && h == 1 {
            return Some(facing(CHAIR, 0, false));
        }
    }
    if v == 11 && (0..=2).contains(&u) && h <= 2 {
        return Some(facing(SHELF, 2, false));
    }
    Some(AIR)
}
