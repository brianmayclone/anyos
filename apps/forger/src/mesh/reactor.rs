//! Shapes of the research desk, the glowing stone and everything a nuclear
//! plant is built from.

use super::furniture::Piece;
use super::textures::{self, COPPER_LIVE, DARK, GLOW, METAL, RED};
use crate::block::{self, *};

/// Brighter than any light that falls on it.
const SHINES: f32 = 2.18;
/// Colours that shine: the blue around a core in water, green stone.
const BLUE: block::Id = DIAMOND_ORE;
const GREEN: block::Id = GREEN_GLASS;

/// Draw one of these. False if it is none of them.
pub(super) fn draw(p: &mut Piece, id: block::Id) -> bool {
    match id {
        DESK => desk(p),
        PITCH => pitch(p),
        CORE => core(p, false),
        CORE_ON => core(p, true),
        MELT => melt(p),
        PUMP => pump(p),
        TURBINE => turbine(p),
        PANEL => panel(p),
        GUARD => guard(p),
        STATION => station(p, false),
        STATION_ON => station(p, true),
        COUNTER => counter(p),
        FUEL_ROD => rod(p, [0.5, 0.06, 0.5], 0.88, false),
        _ => return false,
    }
    true
}

fn legs(p: &mut Piece, high: f32, tile: block::Id) {
    for (x, z) in [(0.05, 0.08), (0.85, 0.08), (0.05, 0.82), (0.85, 0.82)] {
        p.part([x, 0.0, z], [x + 0.1, high, z + 0.1], tile);
    }
}

/// A table with books, a microscope and a sheet somebody works on.
fn desk(p: &mut Piece) {
    legs(p, 0.7, WOOD_LOG);
    p.part([0.0, 0.7, 0.03], [1.0, 0.78, 0.97], WOOD_PLANKS);
    p.part([0.08, 0.5, 0.2], [0.92, 0.7, 0.8], WOOD_PLANKS);
    for (i, tile) in [RED, textures::SHIRT, textures::SHIRT + 3, RED].into_iter().enumerate() {
        let x = 0.06 + i as f32 * 0.075;
        p.part([x, 0.78, 0.08], [x + 0.065, 1.0 - (i % 2) as f32 * 0.04, 0.3], tile);
    }
    p.part([0.3, 0.78, 0.48], [0.68, 0.79, 0.86], SNOW);
    p.part([0.36, 0.79, 0.56], [0.6, 0.794, 0.575], DARK);
    p.part([0.36, 0.79, 0.64], [0.54, 0.794, 0.655], DARK);
    // Foot, arm and tube of the microscope.
    p.part([0.7, 0.78, 0.18], [0.92, 0.81, 0.44], DARK);
    p.part([0.77, 0.81, 0.2], [0.85, 1.1, 0.27], METAL);
    p.part([0.77, 1.02, 0.2], [0.85, 1.09, 0.4], METAL);
    p.part([0.78, 0.9, 0.32], [0.84, 1.2, 0.38], DARK);
    p.part([0.74, 0.86, 0.29], [0.88, 0.875, 0.42], METAL);
}

/// Dark rock with cracks that glow.
fn pitch(p: &mut Piece) {
    p.part([0.0; 3], [1.0; 3], STONE);
    const OUT: f32 = 0.012;
    for (low, high) in [([0.12, 0.3], [0.5, 0.38]), ([0.42, 0.34], [0.5, 0.74]), ([0.5, 0.66], [0.84, 0.74]), ([0.66, 0.14], [0.74, 0.46]), ([0.2, 0.62], [0.28, 0.9])] {
        let light = SHINES * 0.8;
        p.shape([low[0], low[1], -OUT], [high[0], high[1], 1.0 + OUT], GREEN, 0.0, light);
        p.shape([-OUT, low[0], low[1]], [1.0 + OUT, high[0], high[1]], GREEN, 0.0, light);
        p.shape([low[1], -OUT, low[0]], [high[1], 1.0 + OUT, high[0]], GREEN, 0.0, light);
    }
}

/// A bundle of rods between two plates, held by four pillars.
fn core(p: &mut Piece, runs: bool) {
    p.part([0.02, 0.0, 0.02], [0.98, 0.12, 0.98], METAL);
    p.part([0.02, 0.88, 0.02], [0.98, 1.0, 0.98], METAL);
    for (x, z) in [(0.03, 0.03), (0.87, 0.03), (0.03, 0.87), (0.87, 0.87)] {
        p.part([x, 0.12, z], [x + 0.1, 0.88, z + 0.1], DARK);
    }
    for i in 0..9 {
        let (x, z) = (0.24 + (i % 3) as f32 * 0.2, 0.24 + (i / 3) as f32 * 0.2);
        if runs && i % 2 == 0 {
            p.shape([x, 0.12, z], [x + 0.12, 0.88, z + 0.12], BLUE, 0.0, SHINES);
        } else {
            p.part([x, 0.12, z], [x + 0.12, 0.88, z + 0.12], if i % 2 == 0 { METAL } else { DARK });
        }
    }
    if runs {
        // Light between the plates.
        p.shape([0.16, 0.12, 0.16], [0.84, 0.17, 0.84], BLUE, 0.0, SHINES);
        p.shape([0.16, 0.83, 0.16], [0.84, 0.88, 0.84], BLUE, 0.0, SHINES);
    }
}

/// What was a core: a heap that flows and does not cool.
fn melt(p: &mut Piece) {
    for (low, high, hot) in [
        ([0.0, 0.0, 0.0], [1.0, 0.3, 1.0], false),
        ([0.1, 0.3, 0.14], [0.86, 0.52, 0.9], false),
        ([0.28, 0.52, 0.26], [0.66, 0.68, 0.7], false),
        ([0.2, 0.3, 0.02], [0.44, 0.34, 0.98], true),
        ([0.02, 0.3, 0.5], [0.98, 0.33, 0.72], true),
        ([0.36, 0.68, 0.36], [0.58, 0.72, 0.6], true),
        ([0.5, 0.52, 0.18], [0.7, 0.55, 0.84], true),
    ] {
        if hot { p.shape(low, high, GLOW, 0.0, SHINES) } else { p.part(low, high, DARK) }
    }
    p.shape([-0.01, 0.08, 0.2], [1.01, 0.16, 0.34], GLOW, 0.0, SHINES);
    p.shape([0.55, 0.06, -0.01], [0.7, 0.2, 1.01], GLOW, 0.0, SHINES);
}

/// A motor over a round body, with a pipe to either side.
fn pump(p: &mut Piece) {
    p.part([0.06, 0.0, 0.06], [0.94, 0.09, 0.94], DARK);
    p.part([0.2, 0.09, 0.2], [0.8, 0.56, 0.8], METAL);
    p.part([0.15, 0.2, 0.28], [0.85, 0.45, 0.72], METAL);
    p.part([0.28, 0.2, 0.15], [0.72, 0.45, 0.85], METAL);
    for k in [0.0, 0.88] {
        p.part([k, 0.18, 0.34], [k + 0.12, 0.48, 0.66], HOPPER);
        p.part([0.34, 0.18, k], [0.66, 0.48, k + 0.12], HOPPER);
    }
    p.part([0.3, 0.56, 0.3], [0.7, 0.92, 0.7], textures::SHIRT + 3);
    for i in 0..4 {
        let y = 0.61 + i as f32 * 0.075;
        p.part([0.27, y, 0.27], [0.73, y + 0.03, 0.73], DARK);
    }
    p.part([0.36, 0.92, 0.36], [0.64, 0.97, 0.64], DARK);
}

/// A lying drum with rings, a shaft and the generator behind it.
fn turbine(p: &mut Piece) {
    p.part([0.0, 0.0, 0.08], [1.0, 0.14, 0.92], DARK);
    for (x, wide) in [(0.06, 0.3), (0.22, 0.36), (0.4, 0.42)] {
        for (a, b) in [(wide, wide * 0.62), (wide * 0.62, wide)] {
            p.part([x, 0.54 - a, 0.5 - b], [x + 0.17, 0.54 + a, 0.5 + b], METAL);
        }
        p.part([x + 0.15, 0.54 - wide - 0.02, 0.5 - wide * 0.64], [x + 0.18, 0.54 + wide + 0.02, 0.5 + wide * 0.64], DARK);
    }
    p.part([0.58, 0.46, 0.42], [0.68, 0.62, 0.58], METAL);
    p.part([0.68, 0.14, 0.18], [0.98, 0.84, 0.82], HOPPER);
    for i in 0..4 {
        let z = 0.25 + i as f32 * 0.14;
        p.part([0.72, 0.84, z], [0.94, 0.87, z + 0.06], COPPER_LIVE);
    }
}

/// A sloping desk with dials, lamps and levers.
fn panel(p: &mut Piece) {
    p.part([0.03, 0.0, 0.12], [0.97, 0.66, 0.88], HOPPER);
    p.part([0.0, 0.66, 0.06], [1.0, 0.72, 0.94], METAL);
    p.part([0.0, 0.72, 0.06], [1.0, 1.16, 0.3], HOPPER);
    for i in 0..3 {
        let x = 0.1 + i as f32 * 0.29;
        p.part([x, 0.82, 0.3], [x + 0.22, 1.06, 0.315], DARK);
        p.shape([x + 0.02, 0.84, 0.315], [x + 0.2, 1.04, 0.32], SNOW, 0.0, 1.5);
        p.part([x + 0.1, 0.86, 0.32], [x + 0.12, 0.98, 0.326], RED);
    }
    for i in 0..5 {
        let x = 0.12 + i as f32 * 0.17;
        p.shape([x, 0.72, 0.42], [x + 0.06, 0.75, 0.48], if i == 0 { GLOW } else { GREEN }, 0.0, SHINES);
        p.part([x + 0.015, 0.72, 0.66], [x + 0.045, 0.86, 0.69], METAL);
        p.part([x, 0.86, 0.645], [x + 0.06, 0.92, 0.705], RED);
    }
}

/// Rods that hang from magnets, ready to fall.
fn guard(p: &mut Piece) {
    p.part([0.02, 0.78, 0.02], [0.98, 0.92, 0.98], METAL);
    p.part([0.02, 0.0, 0.02], [0.98, 0.08, 0.98], METAL);
    for (x, z) in [(0.03, 0.03), (0.87, 0.03), (0.03, 0.87), (0.87, 0.87)] {
        p.part([x, 0.08, z], [x + 0.1, 0.78, z + 0.1], DARK);
    }
    for (x, z) in [(0.24, 0.24), (0.62, 0.24), (0.24, 0.62), (0.62, 0.62)] {
        p.part([x + 0.03, 0.2, z + 0.03], [x + 0.11, 0.62, z + 0.11], DARK);
        p.part([x, 0.62, z], [x + 0.14, 0.78, z + 0.14], CABLE);
    }
    p.shape([0.44, 0.92, 0.44], [0.56, 1.0, 0.56], GLOW, 0.0, SHINES);
}

/// Coils in a frame, insulators on top and a lamp that tells whether the
/// village has light.
fn station(p: &mut Piece, on: bool) {
    p.part([0.04, 0.0, 0.04], [0.96, 0.12, 0.96], CONCRETE);
    p.part([0.12, 0.12, 0.18], [0.88, 0.74, 0.82], HOPPER);
    for i in 0..5 {
        let x = 0.17 + i as f32 * 0.14;
        p.part([x, 0.18, 0.12], [x + 0.06, 0.68, 0.18], DARK);
        p.part([x, 0.18, 0.82], [x + 0.06, 0.68, 0.88], DARK);
    }
    for x in [0.24, 0.47, 0.7] {
        for k in 0..3 {
            let y = 0.74 + k as f32 * 0.09;
            p.part([x - 0.02, y, 0.44], [x + 0.08, y + 0.05, 0.54], SNOW);
            p.part([x, y + 0.05, 0.46], [x + 0.06, y + 0.09, 0.52], DARK);
        }
        p.part([x + 0.015, 1.0, 0.475], [x + 0.045, 1.06, 0.505], CABLE);
    }
    p.shape([0.78, 0.54, 0.82], [0.86, 0.62, 0.9], if on { GREEN } else { DARK }, 0.0, if on { SHINES } else { 0.6 });
}

/// A box with a dial, a handle and its tube.
fn counter(p: &mut Piece) {
    p.part([0.18, 0.2, 0.3], [0.82, 0.56, 0.7], textures::SHIRT + 2);
    p.shape([0.26, 0.28, 0.7], [0.54, 0.5, 0.715], SNOW, 0.0, 1.2);
    p.part([0.39, 0.31, 0.715], [0.41, 0.45, 0.725], RED);
    p.part([0.62, 0.34, 0.7], [0.74, 0.46, 0.73], DARK);
    p.part([0.26, 0.56, 0.46], [0.32, 0.7, 0.54], DARK);
    p.part([0.68, 0.56, 0.46], [0.74, 0.7, 0.54], DARK);
    p.part([0.26, 0.7, 0.45], [0.74, 0.76, 0.55], DARK);
    p.part([0.84, 0.2, 0.42], [0.96, 0.84, 0.56], METAL);
}

fn rod(p: &mut Piece, [x, y, z]: [f32; 3], long: f32, runs: bool) {
    p.part([x - 0.1, y, z - 0.1], [x + 0.1, y + 0.07, z + 0.1], METAL);
    p.part([x - 0.1, y + long - 0.07, z - 0.1], [x + 0.1, y + long, z + 0.1], METAL);
    for (dx, dz) in [(-0.07, -0.07), (0.02, -0.07), (-0.07, 0.02), (0.02, 0.02)] {
        let (low, high) = ([x + dx, y + 0.07, z + dz], [x + dx + 0.05, y + long - 0.07, z + dz + 0.05]);
        if runs { p.shape(low, high, BLUE, 0.0, SHINES) } else { p.part(low, high, if dx == dz { GREEN } else { METAL }) }
    }
}
