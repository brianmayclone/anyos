//! The boiler of a coal power station: a firebox behind iron doors, and a
//! drum with bands of brass over it.

use super::furniture::Piece;
use super::textures::{self, DARK, GLOW, METAL, RED};
use crate::block::{BRICK, HOPPER, SNOW};

/// Light of the coal behind the doors.
const GLEAMS: f32 = 2.3;

pub(super) fn draw(p: &mut Piece, burns: bool) {
    // Brick around the fire, on a foot of iron.
    p.part([0.0, 0.0, 0.0], [1.0, 0.07, 1.0], DARK);
    p.part([0.03, 0.07, 0.03], [0.97, 0.56, 0.97], BRICK);
    p.part([0.0, 0.56, 0.0], [1.0, 0.62, 1.0], DARK);
    // The drum, round in three steps, and what holds it together.
    for (a, b) in [(0.44, 0.27), (0.38, 0.36), (0.27, 0.42)] {
        p.part([0.5 - a, 0.62, 0.5 - b], [0.5 + a, 0.95, 0.5 + b], HOPPER);
    }
    for y in [0.68, 0.86] {
        for (a, b) in [(0.45, 0.28), (0.39, 0.37), (0.28, 0.43)] {
            p.part([0.5 - a, y, 0.5 - b], [0.5 + a, y + 0.035, 0.5 + b], textures::COPPER_LIVE);
        }
    }
    p.part([0.3, 0.95, 0.3], [0.7, 1.0, 0.7], DARK);
    let (tile, light) = if burns { (GLOW, GLEAMS) } else { (DARK, 0.5) };
    for near in [false, true] {
        // Along the z axis, mirrored for the back.
        let z = |a: f32, b: f32| if near { (1.0 - b, 1.0 - a) } else { (a, b) };
        let mut plate = |x: [f32; 2], y: [f32; 2], deep: [f32; 2], tile, light: Option<f32>| {
            let (z0, z1) = z(deep[0], deep[1]);
            match light {
                Some(light) => p.shape([x[0], y[0], z0], [x[1], y[1], z1], tile, 0.0, light),
                None => p.part([x[0], y[0], z0], [x[1], y[1], z1], tile),
            }
        };
        plate([0.2, 0.8], [0.12, 0.5], [0.0, 0.03], DARK, None);
        // Slits in the doors, and the ash pit below.
        for i in 0..5 {
            let x = 0.27 + i as f32 * 0.1;
            plate([x, x + 0.05], [0.26, 0.44], [-0.008, 0.0], tile, Some(light));
        }
        plate([0.26, 0.74], [0.15, 0.2], [-0.008, 0.0], tile, Some(light * 0.85));
        plate([0.49, 0.51], [0.22, 0.48], [-0.014, 0.0], METAL, None);
        plate([0.42, 0.48], [0.33, 0.36], [-0.03, 0.0], METAL, None);
        plate([0.52, 0.58], [0.33, 0.36], [-0.03, 0.0], METAL, None);
        // A gauge for the steam.
        plate([0.43, 0.57], [0.72, 0.85], [0.05, 0.09], METAL, None);
        plate([0.45, 0.55], [0.74, 0.83], [0.045, 0.05], SNOW, Some(1.3));
        plate([0.495, 0.51], [0.77, 0.82], [0.04, 0.045], RED, None);
    }
    // Steam to the turbines on both sides.
    for x in [-0.0, 0.9] {
        p.part([x, 0.7, 0.42], [x + 0.1, 0.84, 0.58], textures::COPPER_LIVE);
    }
}
