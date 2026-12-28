//! Homes of bees, candles and lanterns, and what somebody carries of them.

use super::furniture::Piece;
use super::{block, textures};
use crate::block::*;
use crate::math::sin_cos;

const GOLD: block::Id = textures::SHIRT + 2;

/// Something round out of two boxes across each other.
fn round(p: &mut Piece, [x, z]: [f32; 2], half: f32, low: f32, high: f32, tile: block::Id) {
    let thin = half * 0.7;
    p.part([x - half, low, z - thin], [x + half, high, z + thin], tile);
    p.part([x - thin, low, z - half], [x + thin, high, z + half], tile);
}

/// Draw one of them. False if it is something else.
pub(super) fn draw(p: &mut Piece, id: block::Id) -> bool {
    match item(id) {
        HIVE => hive(p, combs(id)),
        NEST => nest(p, combs(id).unwrap_or(0)),
        CANDLE => {
            round(p, [0.5, 0.5], 0.17, 0.0, 0.03, textures::METAL);
            candle(p, 0.03, 0.36, 0.07);
        }
        LANTERN => lantern(p),
        _ => return false,
    }
    true
}

fn candle(p: &mut Piece, low: f32, high: f32, half: f32) {
    round(p, [0.5, 0.5], half, low, high, textures::WOOL);
    p.part([0.49, high, 0.49], [0.51, high + 0.035, 0.51], textures::DARK);
    for (r, a, b) in [(0.02, 0.03, 0.06), (0.028, 0.06, 0.1), (0.016, 0.1, 0.15)] {
        p.shape([0.5 - r, high + a, 0.5 - r], [0.5 + r, high + b, 0.5 + r], textures::FLAME, 0.0, 5.0);
    }
}

/// A box on legs with two rooms and a flat roof. Honey shows at the front
/// when combs are full.
fn hive(p: &mut Piece, full: Option<u8>) {
    for (x, z) in [(0.16, 0.18), (0.76, 0.18), (0.16, 0.74), (0.76, 0.74)] {
        p.part([x, 0.0, z], [x + 0.08, 0.16, z + 0.08], WOOD_LOG);
    }
    p.part([0.1, 0.16, 0.12], [0.9, 0.21, 0.97], WOOD_PLANKS);
    p.part([0.14, 0.21, 0.16], [0.86, 0.5, 0.84], WOOD_PLANKS);
    p.part([0.13, 0.5, 0.15], [0.87, 0.53, 0.85], WOOD_LOG);
    p.part([0.14, 0.53, 0.16], [0.86, 0.79, 0.84], WOOD_PLANKS);
    p.part([0.08, 0.79, 0.1], [0.92, 0.85, 0.9], textures::METAL);
    // The way in, on both sides, because a hive has no direction.
    for (a, b) in [(0.835, 0.845), (0.155, 0.165)] {
        p.part([0.3, 0.215, a], [0.7, 0.255, b], textures::DARK);
        for x in [0.4, 0.53] {
            p.part([x, 0.62, a], [x + 0.07, 0.67, b], textures::DARK);
        }
    }
    let Some(full) = full else { return };
    for i in 0..full {
        let x = 0.24 + i as f32 * 0.19;
        for (a, b) in [(0.838, 0.853), (0.147, 0.162)] {
            p.part([x, 0.36, a], [x + 0.14, 0.46, b], GOLD);
            p.part([x + 0.05, 0.3, a], [x + 0.08, 0.36, b], GOLD);
        }
    }
}

/// Grey paper and wax in layers, with a hole below.
fn nest(p: &mut Piece, full: u8) {
    for (half, low, high) in [(0.15, 0.1, 0.2), (0.25, 0.2, 0.33), (0.32, 0.33, 0.52), (0.34, 0.52, 0.7), (0.29, 0.7, 0.84), (0.19, 0.84, 1.0)] {
        round(p, [0.5, 0.5], half, low, high, textures::STRAW);
    }
    for (a, b) in [(0.815, 0.825), (0.175, 0.185)] {
        p.part([0.44, 0.36, a], [0.56, 0.46, b], textures::DARK);
    }
    // Honey runs down.
    for i in 0..full {
        let (s, c) = sin_cos(i as f32 * 2.1 + 0.4);
        round(p, [0.5 + c * 0.24, 0.5 + s * 0.24], 0.035, 0.12 + i as f32 * 0.03, 0.4, GOLD);
    }
}

/// A glass between two plates, with small lights inside.
fn lantern(p: &mut Piece) {
    round(p, [0.5, 0.5], 0.19, 0.0, 0.05, textures::METAL);
    round(p, [0.5, 0.5], 0.19, 0.42, 0.46, textures::METAL);
    round(p, [0.5, 0.5], 0.1, 0.46, 0.5, textures::METAL);
    for (x, z) in [(0.36, 0.36), (0.62, 0.36), (0.36, 0.62), (0.62, 0.62)] {
        p.part([x, 0.05, z], [x + 0.02, 0.42, z + 0.02], textures::METAL);
    }
    p.part([0.49, 0.5, 0.42], [0.51, 0.6, 0.44], textures::METAL);
    p.part([0.49, 0.5, 0.56], [0.51, 0.6, 0.58], textures::METAL);
    p.part([0.49, 0.59, 0.42], [0.51, 0.61, 0.58], textures::METAL);
    for (x, y, z) in [(0.43, 0.13, 0.52), (0.54, 0.2, 0.44), (0.5, 0.29, 0.55), (0.42, 0.33, 0.45), (0.57, 0.35, 0.54)] {
        p.shape([x, y, z], [x + 0.03, y + 0.03, z + 0.03], textures::FLAME, 0.0, 5.0);
    }
}

/// Goods as they lie around. False if it is something else.
pub(super) fn goods(p: &mut Piece, id: block::Id) -> bool {
    if let Some(n) = dye(id) {
        // Powder in a wooden bowl.
        for (half, low, high, tile) in [(0.24, 0.0, 0.08, WOOD_PLANKS), (0.36, 0.08, 0.16, WOOD_PLANKS), (0.43, 0.16, 0.24, WOOD_PLANKS), (0.37, 0.24, 0.32, WOOLS + n), (0.27, 0.32, 0.41, WOOLS + n), (0.15, 0.41, 0.49, WOOLS + n)] {
            round(p, [0.5, 0.5], half, low, high, tile);
        }
        return true;
    }
    match id {
        HONEY => {
            for (half, low, high, tile) in [(0.3, 0.0, 0.46, GOLD), (0.25, 0.46, 0.52, textures::WOOL), (0.31, 0.52, 0.62, textures::STRAW)] {
                round(p, [0.5, 0.5], half, low, high, tile);
            }
            p.part([0.4, 0.14, 0.795], [0.6, 0.32, 0.81], textures::WOOL);
        }
        WAX => {
            p.part([0.14, 0.0, 0.26], [0.86, 0.24, 0.74], textures::STRAW);
            p.part([0.2, 0.24, 0.32], [0.8, 0.3, 0.68], textures::STRAW);
        }
        // A bag of thin cloth on a hoop with a handle.
        NET => {
            p.part([0.47, 0.0, 0.47], [0.53, 0.72, 0.53], WOOD_PLANKS);
            for (low, high) in [([0.24, 0.72, 0.46], [0.76, 0.77, 0.54]), ([0.24, 1.2, 0.46], [0.76, 1.25, 0.54]), ([0.2, 0.74, 0.46], [0.26, 1.23, 0.54]), ([0.74, 0.74, 0.46], [0.8, 1.23, 0.54])] {
                p.part(low, high, WOOD_PLANKS);
            }
            for i in 0..5 {
                let (x, y) = (0.3 + i as f32 * 0.1, 0.8 + i as f32 * 0.1);
                p.part([x - 0.008, 0.77, 0.42], [x + 0.008, 1.2, 0.44], textures::WOOL);
                p.part([0.26, y - 0.028, 0.42], [0.74, y - 0.012, 0.44], textures::WOOL);
            }
        }
        // A basket, and some of them sit on it.
        SWARM => {
            for (half, low, high) in [(0.3, 0.0, 0.14), (0.35, 0.14, 0.34), (0.29, 0.34, 0.48), (0.17, 0.48, 0.57)] {
                round(p, [0.5, 0.5], half, low, high, textures::STRAW);
            }
            for i in 0..9 {
                let (s, c) = sin_cos(i as f32 * 2.4);
                let (x, y, z) = (0.5 + c * 0.33, 0.1 + i as f32 * 0.035, 0.5 + s * 0.33);
                p.part([x - 0.035, y, z - 0.03], [x, y + 0.035, z + 0.03], GOLD);
                p.part([x, y, z - 0.03], [x + 0.03, y + 0.035, z + 0.03], textures::DARK);
            }
        }
        GLOWWORM => {
            p.part([0.3, 0.1, 0.42], [0.56, 0.26, 0.58], textures::DARK);
            p.part([0.22, 0.12, 0.43], [0.3, 0.24, 0.57], textures::HAIR);
            p.shape([0.56, 0.1, 0.43], [0.76, 0.25, 0.57], textures::FLAME, 0.0, 5.0);
            p.part([0.34, 0.26, 0.28], [0.62, 0.28, 0.46], textures::WOOL);
            p.part([0.34, 0.26, 0.54], [0.62, 0.28, 0.72], textures::WOOL);
        }
        _ => return false,
    }
    true
}
