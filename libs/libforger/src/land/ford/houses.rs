//! Plot-local plans. The caller handles both rotation and edited lots.
use super::Role;
use crate::block::{self, Id};

#[path = "houses/civic.rs"]
mod civic;
#[path = "houses/storeys.rs"]
mod storeys;

// Amber bulbs set into a dark enamel panel. When looking into the
// entrance, increasing local x is to the viewer's left.
fn marquee(cinema: bool, u: i32, row: i32) -> block::Id {
    let film = [
        [5, 5, 6, 5, 5],
        [7, 2, 2, 2, 7],
        [5, 7, 7, 7, 5],
        [7, 5, 5, 5, 7],
    ];
    let diner = [[6, 5, 6, 5, 6], [2, 5, 7, 5, 5], [6, 5, 6, 5, 5]];
    let word: &[[u8; 5]] = if cinema { &film } else { &diner };
    let col = 2 * word.len() as i32 - 1 - u;
    if (0..5).contains(&row)
        && col >= 0
        && col % 4 < 3
        && word
            .get((col / 4) as usize)
            .is_some_and(|glyph| glyph[4 - row as usize] & (4 >> (col % 4)) != 0)
    {
        block::LAMP_ON
    } else {
        block::BASALT
    }
}

/// Front at v=0. Translate the left edge to a centred aisle just once.
pub fn cell(role: Role, era: u8, [x, y, v]: [i32; 3], seed: u32) -> Option<Id> {
    if !(0..=52).contains(&y) || !(1..=5).contains(&era) {
        return None;
    }
    let [width, depth] = role.size();
    if !(0..width).contains(&x) || !(0..depth).contains(&v) {
        return None;
    }
    let w = width / 2;
    let u = x - w;
    let pos = [u, y, v];
    match role {
        Role::Hall => return civic::hall(era, pos, seed),
        Role::Belfry => return civic::belfry(era, pos, seed),
        _ => {}
    }
    use block::*;
    let facing = |item, direction| {
        set_cell(Set {
            item,
            direction,
            second: false,
            open: false,
        })
    };
    let a = u.abs();
    let end = depth - 1;
    let show = role == Role::Show;
    let station = role == Role::Station;
    let home = role == Role::Home;
    let upper = era >= 2 && (home || role == Role::Store);
    if upper && (y >= 5 || u == -3 && v == 11 && y > 0) {
        return storeys::above(pos, era, seed, home);
    }
    if upper && u == -3 && v == 12 && y > 0 {
        return Some(BRICK);
    }
    let smith = role == Role::Smith;
    let inn = role == Role::Inn;
    let height = if show {
        9
    } else if station {
        7
    } else if home {
        5
    } else {
        6
    };
    let frame = match era {
        1 => WOOD_LOG,
        2 => BRICK,
        3 => SANDSTONE,
        4 => CONCRETE,
        _ => LIMESTONE,
    };
    let wall = match era {
        1 => WOOD_PLANKS,
        2 => BRICK,
        3 => {
            if home {
                CLAY
            } else {
                LIMESTONE
            }
        }
        4 => CONCRETE,
        _ => GLASS,
    };
    let trim = [AMBER_GLASS, RED_GLASS, GREEN_GLASS][(seed % 3) as usize];
    let light = if era <= 2 { LANTERN } else { LAMP_ON };
    let front = if station { 5 } else { 2 };
    let edge = a == w || v == end || v == front;
    if y == 0 {
        return Some(if era == 1 {
            WOOD_PLANKS
        } else if v < front || station {
            COBBLESTONE
        } else if era < 3 || home {
            WOOD_PLANKS
        } else if a == 2 {
            CLAY
        } else {
            LIMESTONE
        });
    }
    if era == 1 && !station && !home {
        // Stepped false front above the porch, with a projecting cornice.
        let top = height + 1 + i32::from(a <= w - 2) + i32::from(a <= 2);
        if v == 0 && y >= height && y <= top {
            return Some(if y == top || a == w {
                WOOD_LOG
            } else if y == height + 1 && a <= 2 {
                CLAY
            } else {
                WOOD_PLANKS
            });
        }
        if y == 4 && v <= front {
            return Some(WOOD_PLANKS);
        }
    }
    if era == 3
        && (show || inn)
        && v <= 1
        && a <= if show { 9 } else { 7 }
        && (height..=height + 6).contains(&y)
    {
        return Some(if v == 0 {
            marquee(show, u, y - height - 1)
        } else {
            BASALT
        });
    }
    // A row of counter stools under the diner windows.
    if inn && era == 3 && (2..=6).contains(&u) && y == 1 {
        if v == 4 {
            return Some(facing(CHAIR, 2));
        }
        if v == 5 {
            return Some(TABLE);
        }
    }
    if smith && u == w - 1 && v == end - 1 && (1..=height + 4).contains(&y) {
        return Some(BRICK);
    }
    // Pitched clay gables give way to a projecting cinema marquee,
    // a glazed concourse and a planted roof with a landing circle.
    if y >= height {
        let rise = if era <= 2 || home && era < 5 {
            (w - a) / 3
        } else {
            0
        };
        if y == height + rise {
            return Some(if era == 5 {
                let r = u * u + (v - depth / 2).pow(2);
                if (10..=18).contains(&r) {
                    LAMP_ON
                } else if a == w || v == end {
                    MOSS
                } else {
                    CONCRETE
                }
            } else if station && a < 4 || show && era >= 3 && v <= front {
                GLASS
            } else if rise > 0 || era <= 2 {
                CLAY
            } else {
                frame
            });
        }
        if y < height + rise {
            return Some(if v == front || v == end {
                if a <= 1 {
                    trim
                } else {
                    wall
                }
            } else {
                AIR
            });
        }
        if era == 5 && y == height + 1 && (a == w || v == end) && (u + v).rem_euclid(4) != 0 {
            return Some(LEAVES);
        }
        if v == 0 && !home && era <= 2 && y <= height + 1 && a <= w - 2 {
            return Some(WOOD_PLANKS);
        }
        return None;
    }
    if v < front {
        if v == 1 && (a == w - 1 || station && a == 5) {
            return Some(frame);
        }
        if y == height - 1 && v == 0 && !home {
            return Some(if era >= 3 && (a % 3 == 1 || show && a == 0) {
                light
            } else if a < w {
                trim
            } else {
                frame
            });
        }
        if y == height - 2 && v == 1 && a == 2 {
            return Some(light);
        }
        if inn && era == 1 && a >= 4 && a <= 6 && v == 0 && y == 1 {
            return Some(if a == 5 { GLASS } else { WOOD_PLANKS });
        }
        if station && y == 1 && v == 2 && a > 4 && a % 4 != 0 {
            return Some(facing(CHAIR, 0));
        }
        return Some(AIR);
    }
    if edge {
        if v == front && a <= 1 && y <= 3 {
            return Some(AIR);
        }
        let post = a == w && (v == front || v == end || v % 4 == 0)
            || a % 4 == 0 && (v == front || v == end);
        return Some(if post || y == height - 1 {
            frame
        } else if y >= 2 && y <= 4 && !(show && v == end) {
            if y == 4 && !home {
                trim
            } else {
                GLASS
            }
        } else {
            wall
        });
    }
    if y == height - 1 && a == 3 && v % 5 == 0 {
        return Some(light);
    }
    if show {
        if v >= end - 4 && y == 1 {
            return Some(WOOD_PLANKS);
        }
        if v == end - 1 && a <= 6 && (3..=7).contains(&y) {
            return Some(match era {
                1 | 2 => {
                    if a == 6 {
                        BRICK
                    } else {
                        WOOD_PLANKS
                    }
                }
                3 | 4 => LIMESTONE,
                _ => {
                    if a == 6 || y == 7 {
                        LAMP_ON
                    } else {
                        trim
                    }
                }
            });
        }
        if (5..end - 5).contains(&v) && v % 2 == 1 && (2..=7).contains(&a) && y == 1 {
            return Some(facing(CHAIR, 2));
        }
    } else if home {
        if v == end - 2 && u == 3 && y == 1 {
            return Some(block::set_cell(block::Set {
                item: BED,
                direction: 2,
                second: false,
                open: false,
            }));
        }
        if v == end - 1 && u == 3 && y == 1 {
            return Some(block::set_cell(block::Set {
                item: BED,
                direction: 2,
                second: true,
                open: false,
            }));
        }
        if v == 6 && u == -3 && y == 1 {
            return Some(TABLE);
        }
        if v == 5 && u == -3 && y == 1 {
            return Some(facing(CHAIR, 2));
        }
        if v == end - 1 && u < 0 && y <= 2 {
            return Some(facing(SHELF, 2));
        }
    } else {
        if u > 1 && u <= w - 2 && v == front + 3 && y == 1 {
            return Some(if smith { WORKBENCH } else { TABLE });
        }
        if a == w - 1 && v > front + 4 && v < end - 1 && y <= 3 {
            return Some(if smith {
                COBBLESTONE
            } else {
                facing(SHELF, if u < 0 { 3 } else { 1 })
            });
        }
        if inn && u < -1 && u % 3 == 0 && y == 1 && (5..=11).contains(&v) {
            return Some(match v % 4 {
                0 => TABLE,
                1 => facing(CHAIR, 0),
                3 => facing(CHAIR, 2),
                _ => AIR,
            });
        }
        if station && v == end - 1 && a <= 6 && y == 3 {
            return Some(if era >= 3 { AMBER_GLASS } else { WOOD_PLANKS });
        }
    }
    Some(AIR)
}

#[cfg(test)]
#[path = "houses/tests.rs"]
mod tests;
