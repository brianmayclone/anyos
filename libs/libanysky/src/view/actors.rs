//! The people of the island, small and full of brass.

use super::shape::*;
use crate::math::*;

const SKIN: [Paint; 4] = [[0.80, 0.60, 0.46, 0.0], [0.62, 0.42, 0.30, 0.0], [0.40, 0.26, 0.18, 0.0], [0.88, 0.70, 0.58, 0.0]];

/// Somebody standing at the origin and looking to +x. `step` moves the legs.
/// The first level wears leather and goggles, the second waistcoat and hat.
pub fn person(s: &mut Shape, level: u8, look: u32, step: f32) {
    let skin = SKIN[(look >> 4) as usize % 4];
    let coat: Paint = match (level, look % 4) {
        (1, 0) => LEATHER,
        (1, 1) => [0.34, 0.30, 0.22, 0.0],
        (1, 2) => [0.45, 0.32, 0.20, 0.0],
        (1, _) => [0.28, 0.30, 0.30, 0.0],
        (_, 0) => [0.42, 0.12, 0.12, 0.0],
        (_, 1) => [0.13, 0.25, 0.32, 0.0],
        (_, 2) => [0.24, 0.17, 0.30, 0.0],
        _ => [0.16, 0.26, 0.17, 0.0],
    };
    let swing = sin(step) * 0.06;
    let bob = 0.008 * sin(step * 2.0);
    for (z, k) in [(0.032, swing), (-0.032, -swing)] {
        s.paint(DARK_WOOD).tube([k, 0.0, z], [0.0, 0.16, z], 0.024, 0.026, 5);
        s.paint(coat).tube([0.0, 0.29 + bob, z * 2.3], [-k * 0.9, 0.17 + bob, z * 2.6], 0.02, 0.018, 5);
        s.paint(if level == 2 && z > 0.0 { BRASS } else { skin }).ball([-k * 0.95, 0.155 + bob, z * 2.6], [0.022; 3], 5);
    }
    s.paint(coat).tube([0.0, 0.14 + bob, 0.0], [0.0, 0.31 + bob, 0.0], 0.062, 0.05, 8);
    s.paint(BRASS).ring([0.0, 0.175 + bob, 0.0], 0.057, 0.009, 8);
    if level == 1 {
        s.paint([0.55, 0.36, 0.20, 0.05]).block([0.045, 0.12 + bob, 0.0], [0.03, 0.15, 0.08]);
    } else {
        s.paint([0.85, 0.80, 0.70, 0.0]).block([0.05, 0.24 + bob, 0.0], [0.02, 0.06, 0.03]);
    }
    s.paint(skin).ball([0.0, 0.365 + bob, 0.0], [0.047, 0.052, 0.045], 8);
    // Goggles, up on the forehead or in front of the eyes.
    let y = if look >> 8 & 1 == 0 { 0.395 } else { 0.37 } + bob;
    for z in [-0.02, 0.02] {
        s.paint(BRASS).tube([0.03, y, z], [0.056, y, z], 0.017, 0.017, 6);
        s.paint([0.45, 0.85, 0.80, 1.35]).tube([0.056, y, z], [0.059, y, z], 0.012, 0.012, 6);
    }
    let hat = 0.405 + bob;
    match (level, look >> 6 & 3) {
        (1, 0 | 1) => { s.paint(LEATHER).dome([0.0, hat - 0.015, 0.0], [0.052, 0.04, 0.05], 8); }
        (1, 2) => { s.paint([0.50, 0.24, 0.12, 0.0]).dome([-0.008, hat - 0.02, 0.0], [0.05, 0.035, 0.05], 8); }
        (1, _) => { s.paint(BRASS).dome([0.0, hat - 0.015, 0.0], [0.056, 0.046, 0.054], 8); }
        (_, 0 | 1) => {
            // A top hat with a gear in its band.
            s.paint(COAL).post([0.0, hat, 0.0], 0.012, 0.075, 10).post([0.0, hat, 0.0], 0.09, 0.047, 10);
            s.paint(coat).post([0.0, hat + 0.012, 0.0], 0.018, 0.05, 10);
            s.paint(BRASS).within(mul(&moved([0.02, hat + 0.022, 0.05]), &sized([0.024; 3])), |s| { s.gear(1.0, 0.4, 6); });
        }
        _ => { s.paint([0.36, 0.30, 0.22, 0.0]).dome([0.0, hat - 0.01, 0.0], [0.06, 0.03, 0.056], 8).block([0.05, hat - 0.012, 0.0], [0.05, 0.01, 0.07]); }
    }
}
