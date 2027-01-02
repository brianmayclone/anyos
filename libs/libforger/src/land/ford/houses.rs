//! What the houses of the town at the ford look like in each of its ages.
//! The front is at v = 0, the floor at up = 0.

use super::Role;
use crate::block::{self, Id};

/// A block of a house. `None` leaves what is there.
pub fn cell(role: Role, era: u8, [u, up, v]: [i32; 3], _seed: u32) -> Option<Id> {
    let [w, d] = role.size();
    let tall = match role {
        Role::Belfry => 24,
        Role::Hall => 12,
        Role::Home => 5,
        _ => 6,
    };
    let wall = if era == 1 { block::WOOD_PLANKS } else if matches!(role, Role::Hall | Role::Belfry) { block::LIMESTONE } else { block::BRICK };
    let side = u == 0 || v == 0 || u == w - 1 || v == d - 1;
    match up {
        0 => Some(block::WOOD_PLANKS),
        _ if up == tall => Some(wall),
        _ if up > tall => None,
        1..=3 if v == 0 && (u - w / 2).abs() <= 1 => Some(block::AIR),
        2..=3 if side && (u + v) % 4 == 2 => Some(block::GLASS),
        _ if side => Some(wall),
        _ => Some(block::AIR),
    }
}
