//! Glockenfurt's council gallery and separate river bell. The central aisle,
//! stairs and bell ladder stay in place as the town changes around them.
use super::Role;
use crate::block::{self, Id};

// Warm rolled sheets and green patina use the existing clay and glass palette.
const COPPER: Id = block::CLAY;
const PALE: Id = block::LIMESTONE;

fn facing(item: Id, direction: u8) -> Id {
    block::set_cell(block::Set {
        item,
        direction,
        second: false,
        open: false,
    })
}

fn beam(era: u8) -> Id {
    if era == 1 {
        block::WOOD_LOG
    } else {
        PALE
    }
}

fn pane(era: u8, seed: u32) -> Id {
    match era {
        1 => block::GLASS,
        2 => block::AMBER_GLASS,
        3 => {
            if seed & 1 == 0 {
                block::RED_GLASS
            } else {
                block::AMBER_GLASS
            }
        }
        4 => block::GLASS,
        _ => block::GREEN_GLASS,
    }
}

/// A covered walk on the market. The original wooden arcade gains masonry
/// arches, a strip of coloured lights, a glass awning, then hanging gardens.
fn arcade(era: u8, a: i32, y: i32, v: i32, seed: u32) -> Option<Id> {
    let edge = Role::Hall.size()[0] / 2;
    let post = a == edge || a % 6 == 3;
    if y == 6 {
        return Some(match era {
            1 => block::WOOD_PLANKS,
            4.. if v > 0 && !post => block::GLASS,
            _ if v == 0 => COPPER,
            _ => PALE,
        });
    }
    if v == 1 && y <= 5 && post {
        return Some(if y == 1 || y == 5 { PALE } else { beam(era) });
    }
    if y == 5 && v == 1 && matches!(a % 6, 2 | 4) {
        return Some(beam(era));
    }
    if v == 0 && y == 5 && era == 3 {
        return Some(if post {
            block::LAMP_ON
        } else {
            pane(era, seed)
        });
    }
    if y == 5 && v == 2 && a % 6 == 0 {
        return Some(if era < 3 {
            block::LANTERN
        } else {
            block::LAMP_ON
        });
    }
    if (v == 0 || a == edge) && y == 7 {
        return Some(if era >= 5 && a >= 5 {
            block::MOSS
        } else if era >= 4 {
            block::GLASS
        } else {
            block::FENCE
        });
    }
    if era == 5 && v == 0 && a >= 5 && (8..=8 + (a % 3 == 1) as i32).contains(&y) {
        return Some(block::LEAVES);
    }
    None
}

/// A tall octagonal skylight opens directly into the atrium. The ribs
/// continue through the copper cap, so the river side has the same outline.
fn lantern(era: u8, a: i32, b: i32, y: i32) -> Option<Id> {
    let peak = [24, 40, 43, 47, 52][era as usize - 1];
    let drop = peak - y;
    let (r, short) = (a.max(b), a.min(b));
    let inside = |size| r <= size && a + b <= size + size / 2;
    let rib = short == 0 || short == 3;
    if drop < 0 {
        return None;
    }
    if drop <= 6 {
        let size = match era {
            1 => drop,
            2 | 3 => [0, 1, 3, 4, 5, 6, 6][drop as usize],
            _ => [0, 1, 2, 4, 4, 6, 6][drop as usize],
        };
        if !inside(size) {
            return None;
        }
        // Keep adjacent steps joined even when the cap narrows by two.
        if drop >= 3 && inside(size - 3) {
            return Some(block::AIR);
        }
        return Some(match era {
            1 if !rib => block::WOOD_PLANKS,
            3 if drop == 5 => block::LAMP_ON,
            5 if !rib => block::GREEN_GLASS,
            _ if era > 1 && rib && r > 0 => PALE,
            _ => COPPER,
        });
    }
    if inside(5) {
        return Some(block::AIR);
    }
    Some(match era {
        3 if drop == 7 && !rib => block::RED_GLASS,
        _ if drop == 7 || y % 6 == 0 => COPPER,
        _ if rib => beam(era),
        1 => block::GLASS,
        2 => block::AMBER_GLASS,
        5 => block::GREEN_GLASS,
        _ => block::GLASS,
    })
}

/// The long gallery wings step down towards the side streets. Their
/// projecting eaves turn into planted ledges around the last glass hall.
fn roof(era: u8, a: i32, y: i32, v: i32) -> Option<Id> {
    let [width, depth] = Role::Hall.size();
    let edge = width / 2;
    let b = (v - (depth + 3) / 2).abs();
    let end = v == 4 || v == depth - 1;
    if a.max(b) <= 6 && a + b <= 9 {
        return lantern(era, a, b, y);
    }
    let base = [11, 15, 16, 18, 20][era as usize - 1];
    let top = base + (edge - a.max(6)) / 3;
    let rib = (v - 4) % 6 == 0;
    if y > top {
        if era == 5 && a >= 8 && (a == edge || end) {
            return match y - top {
                1 => Some(block::MOSS),
                2 => Some(block::LEAVES),
                3 if (v + a) % 4 == 0 => Some(block::LEAVES),
                _ => None,
            };
        }
        return None;
    }
    if y >= top - 1 {
        return Some(if a <= 3 && !rib && era >= 2 {
            block::GLASS
        } else if era == 1 && a > 6 {
            block::WOOD_PLANKS
        } else if rib && a <= 6 {
            PALE
        } else {
            COPPER
        });
    }
    if a == edge || end {
        let post = if a == edge { b % 3 == 0 } else { a % 3 == 0 };
        return Some(if y % 6 == 0 {
            COPPER
        } else if post {
            beam(era)
        } else if era == 5 {
            block::GREEN_GLASS
        } else {
            block::GLASS
        });
    }
    Some(block::AIR)
}

pub(super) fn hall(era: u8, [u, y, v]: [i32; 3], seed: u32) -> Option<Id> {
    let [width, depth] = Role::Hall.size();
    let edge = width / 2;
    if !(-edge..=edge).contains(&u) || !(0..depth).contains(&v) || y < 0 {
        return None;
    }
    let a = u.abs();
    if y == 0 {
        return Some(if a == 3 || v == 4 || v == 18 {
            COPPER
        } else if v < 5 || a < 3 {
            PALE
        } else {
            block::WOOD_PLANKS
        });
    }
    if v < 4 {
        return arcade(era, a, y, v, seed).or(Some(block::AIR));
    }
    if y >= 11 {
        return roof(era, a, y, v);
    }
    if v == 4 || v == depth - 1 || a == edge {
        let h = y % 6;
        if a <= 1 && (1..=3).contains(&h) && (v == 4 || y < 6) {
            return Some(block::AIR);
        }
        let pier = if a == edge {
            (v - 4) % 3 == 0
        } else {
            a % 3 == 0
        };
        return Some(if h == 0 {
            COPPER
        } else if pier {
            beam(era)
        } else if h == 1 && era <= 3 {
            if era == 1 {
                block::WOOD_PLANKS
            } else {
                PALE
            }
        } else if h == 5 || era == 3 && h == 4 {
            pane(era, seed)
        } else {
            block::GLASS
        });
    }
    // A rung against each riser, as on city stairs. Leave the slot open
    // through the upper floor and a two-block landing beyond the last step.
    if (10..=11).contains(&a) && (8..=14).contains(&v) {
        let rise = v - 8;
        if y == rise {
            return Some(block::WOOD_PLANKS);
        }
        if a == 10 && rise < 6 && y == rise + 1 {
            return Some(facing(block::LADDER, 2));
        }
        if rise > 0 && y <= 6 {
            return Some(block::AIR);
        }
    }
    let gallery = a >= 6 || v <= 6 || v >= 18;
    if y == 6 && gallery {
        return Some(block::WOOD_PLANKS);
    }
    if y == 7 && (a == 6 && (6..=18).contains(&v) || a < 6 && matches!(v, 6 | 18)) {
        return Some(block::FENCE);
    }
    if a == 6 && matches!(v, 8 | 13 | 17) {
        return Some(beam(era));
    }
    if a == 7 && matches!(v, 8 | 16) && matches!(y, 5 | 10) {
        return Some(if era < 3 {
            block::LANTERN
        } else {
            block::LAMP_ON
        });
    }
    // Clerk's desks downstairs and the open council table above.
    if a == edge - 1 && (8..=18).contains(&v) && matches!(y, 1 | 2 | 7 | 8) {
        return Some(facing(block::SHELF, if u < 0 { 3 } else { 1 }));
    }
    if (2..=4).contains(&a) && y == 1 && v == 12 || a <= 4 && y == 7 && v == 20 {
        return Some(block::TABLE);
    }
    if a % 2 == 0 && a <= 4 && (y == 1 && v == 13 && a > 0 || y == 7 && v == 21) {
        return Some(facing(block::CHAIR, 0));
    }
    Some(block::AIR)
}

/// A tapering, open copper lantern over a bell visible from all four sides.
/// Landings are pierced on the river side by a single continuous ladder.
pub(super) fn belfry(era: u8, [u, y, v]: [i32; 3], seed: u32) -> Option<Id> {
    if !(-4..=4).contains(&u) || !(0..=8).contains(&v) || y < 0 {
        return None;
    }
    let (a, b) = (u.abs(), (v - 4).abs());
    let (r, short) = (a.max(b), a.min(b));
    let deck = match era {
        1 => 8,
        2 | 3 => 24,
        4 => 28,
        _ => 32,
    };
    let h = y - deck;
    if y == 0 {
        return Some(if r < 3 { PALE } else { block::COBBLESTONE });
    }
    if h >= 6 {
        let &radius = [4, 3, 2, 1, 1, 0].get((h - 6) as usize)?;
        return (r <= radius && a + b <= radius + radius / 2).then_some(if h == 11 && era >= 3 {
            block::LAMP_ON
        } else if h == 10 && r == 1 && era > 1 {
            pane(era, seed)
        } else {
            COPPER
        });
    }
    if h > 0 {
        if r == 3 && short == 3 {
            return Some(beam(era));
        }
        if h == 1 && r == 4 {
            return Some(if era >= 4 { block::GLASS } else { block::FENCE });
        }
        // Bell, flared lip and suspended clapper.
        if h == 5 && b == 0 && a <= 3 {
            return Some(block::WOOD_LOG);
        }
        if r == 0 && h >= 2 || h == 3 && r == 1 {
            return Some(if h == 2 { block::BASALT } else { COPPER });
        }
        return Some(block::AIR);
    }
    if u == 0 && v == 7 {
        return Some(facing(block::LADDER, 2));
    }
    if y % 4 == 0 {
        return Some(if r <= 3 { block::WOOD_PLANKS } else { COPPER });
    }
    if r < 4 {
        return Some(block::AIR);
    }
    if v == 0 && a <= 1 && y <= 3 {
        return Some(block::AIR);
    }
    if short >= 3 || u == 0 && v == 8 {
        return Some(beam(era));
    }
    if era == 1 {
        return Some(if short == 2 {
            block::WOOD_PLANKS
        } else {
            block::AIR
        });
    }
    if era == 5 && short == 2 && y % 4 == 1 {
        return Some(block::LEAVES);
    }
    Some(if y % 4 == 3 {
        pane(era, seed)
    } else {
        block::GLASS
    })
}

#[test]
fn the_hall_keeps_an_open_atrium_and_rises_above_the_bell() {
    for (era, peak) in [(1, 24), (2, 40), (3, 43), (4, 47), (5, 52)] {
        let [width, depth] = Role::Hall.size();
        let centre = |y| super::cell(Role::Hall, era, [width / 2, y, (depth + 3) / 2], 0);
        for y in 1..peak - 2 {
            assert_eq!(centre(y), Some(block::AIR), "era {era} blocked at {y}");
        }
        assert_eq!(centre(peak), Some(COPPER));
        assert_eq!(centre(peak + 1), None);
        assert_eq!(belfry(era, [0, peak, 4], 0), None);
    }
}
