//! A pair of open stairs and a bank of lifts. All heights are relative to
//! the lobby slab. In the local plan z decreases towards the top landing.
use crate::block::{self, Id, AIR, BATTERY, CONCRETE, GLASS, LIFT, WOOD_PLANKS};

const STOREY: i32 = 5;
// A piston reaches 96 cells. Taller towers change cars at the middle landing.
const ONE_CAR: i32 = 96 / STOREY;

/// The core occupies the same cells on every storey, including setbacks.
/// The lobby at z=19 leads straight into the aisle at x=14..16.
pub(super) fn core(x: i32, z: i32, h: i32, floors: i32) -> Option<Id> {
    let roof = floors * STOREY;
    if !(12..=20).contains(&x) || !(12..=19).contains(&z) || !(0..=roof).contains(&h) {
        return None;
    }
    let slab = if h % STOREY == 0 { CONCRETE } else { AIR };
    if x <= 13 && (14..=19).contains(&z) {
        let tread = 19 - z;
        // The last tread is level with the next landing. Leave the slot
        // above the other four open, even at the roof.
        if h == 0 || h >= tread && (h - tread) % STOREY == 0 {
            return Some(if tread == 0 || h == 0 {
                CONCRETE
            } else {
                WOOD_PLANKS
            });
        }
        // Rungs on the left risers let the player walk up with the normal
        // climb control. The local z axis is reversed in the world.
        if x == 12 && tread < STOREY && h > tread && (h - tread) % STOREY == 1 {
            return Some(block::set_cell(block::Set {
                item: block::LADDER,
                direction: 2,
                second: false,
                open: false,
            }));
        }
        return Some(AIR);
    }

    if x < 17 || z > 18 {
        return Some(slab);
    }
    let change = if floors > ONE_CAR {
        (floors / 2) * STOREY
    } else {
        roof
    };
    for (front, base, end) in [(13, 0, change), (16, change, roof)] {
        if base == end || !(front - 1..=front + 2).contains(&z) || h < base {
            continue;
        }
        let shaft = (18..=19).contains(&x) && (front..=front + 1).contains(&z);
        if h > end + 2 {
            // The lower car needs exactly two free cells above its last
            // stop. A lintel across the shaft limits the piston there.
            if shaft && h == end + 3 {
                return Some(CONCRETE);
            }
            continue;
        }
        if shaft {
            return Some(if h == base { LIFT } else { AIR });
        }
        // One 4 kW battery beside each 2x2 platform, set into the rear wall.
        if x == 20 && z == front && h == base {
            return Some(BATTERY);
        }
        // A lift recognises a stop by two empty cells above a solid sill.
        // Keep the side and rear walls continuous and the doors facing west.
        if x == 17 && (front..=front + 1).contains(&z) {
            return Some(if matches!(h % STOREY, 1 | 2) {
                AIR
            } else {
                CONCRETE
            });
        }
        return Some(if x == 20 && h % STOREY != 0 {
            GLASS
        } else {
            CONCRETE
        });
    }
    Some(slab)
}
