//! What a material is like apart from its colour: how high each point lies,
//! how rough it is, how much open air it sees, and whether it is bare metal.
//! All of it follows from the heights that `fine.rs` paints.

use alloc::vec::Vec;

use super::fine;
use super::*;

/// Heights below the highest points that the picture can tell, in the units of
/// `fine.rs`: 256 are as deep as a tile is wide.
pub const DEEP: f32 = 16.0;

/// Roughness of what lies high and of what lies low, and the part of metal.
pub fn kind(id: block::Id) -> [f32; 3] {
    match id {
        METAL => [0.29, 0.63, 1.0],
        COPPER_LIVE => [0.34, 0.6, 1.0],
        block::GRASS => [0.66, 0.93, 0.0],
        block::DIRT | GRASS_BANK => [0.81, 0.98, 0.0],
        block::SAND => [0.73, 0.91, 0.0],
        block::GRAVEL => [0.58, 0.94, 0.0],
        block::BRICK => [0.68, 0.95, 0.0],
        block::WOOD_LOG | PINE_BARK => [0.74, 0.96, 0.0],
        block::MOSS => [0.72, 0.94, 0.0],
        block::CAVE_ICE => [0.16, 0.3, 0.0],
        block::CRYSTAL | block::OBSIDIAN => [0.14, 0.3, 0.0],
        block::GLASS | block::RED_GLASS | block::GREEN_GLASS | block::AMBER_GLASS => [0.08, 0.1, 0.0],
        block::FLOWSTONE => [0.38, 0.55, 0.0],
        block::CLAY | block::CONCRETE_WET => [0.5, 0.62, 0.0],
        block::WOOD_PLANKS | block::WORKBENCH => [0.55, 0.85, 0.0],
        block::GOLD_ORE | block::IRON_ORE | block::DIAMOND_ORE => [0.5, 0.9, 0.0],
        block::STONE | block::LIMESTONE | block::COBBLESTONE | block::BEDROCK | block::COAL_ORE => [0.72, 0.95, 0.0],
        block::SNOW => [0.6, 0.75, 0.0],
        block::LEAVES | CANOPY | block::NEEDLES | NEEDLE_TOP => [0.55, 0.8, 0.0],
        _ => [0.84, 0.97, 0.0],
    }
}

/// The mean of the heights within some points around each, which goes on at
/// the other side of the tile.
fn soft(heights: &[f32], size: usize, reach: usize) -> Vec<f32> {
    let along = |from: &[f32], step: usize, next: usize| {
        let mut out = alloc::vec![0.0; from.len()];
        for line in 0..size {
            let at = |i: usize| line * next + i % size * step;
            let mut sum: f32 = (0..=2 * reach).map(|i| from[at(i + size - reach)]).sum();
            for i in 0..size {
                out[at(i)] = sum / (2 * reach + 1) as f32;
                sum += from[at(i + reach + 1)] - from[at(i + size - reach)];
            }
        }
        out
    };
    along(&along(heights, 1, size), size, 1)
}

/// Four values for each point: height, roughness, open air, metal.
pub fn picture(id: block::Id, size: usize) -> Vec<u8> {
    let heights = fine::heights(id, size);
    let mut order = heights.clone();
    order.sort_unstable_by(|a, b| a.total_cmp(b));
    // Single crumbs may stand out of the top.
    let top = order[order.len() * 49 / 50];
    let [near, wide] = [size / 64, size / 20].map(|reach| soft(&heights, size, reach.max(1)));
    let [high, low, metal] = kind(id);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut out = Vec::with_capacity(size * size * 4);
    for (i, h) in heights.iter().enumerate() {
        let up = (1.0 - (top - h) / DEEP).clamp(0.0, 1.0);
        // What lies deeper than its surroundings sees less of the sky.
        let open = 1.0 - ((near[i] - h).max(0.0) * 0.10 + (wide[i] - h).max(0.0) * 0.07).min(0.75);
        let rough = low + (high - low) * open * (0.4 + 0.6 * up);
        out.extend([byte(up), byte(rough), byte(open), byte(metal)]);
    }
    out
}

#[test]
fn joints_lie_deep_and_dark() {
    const SIZE: usize = 128;
    for id in [block::BRICK, block::COBBLESTONE, block::WOOD_PLANKS] {
        let mut all: Vec<[u8; 4]> = picture(id, SIZE).chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        all.sort_by_key(|p| p[0]);
        let mean = |of: &[[u8; 4]], k: usize| of.iter().map(|p| p[k] as f32).sum::<f32>() / of.len() as f32;
        let (low, high) = (&all[..all.len() / 20], &all[all.len() / 2..]);
        assert!(mean(low, 0) + 40.0 < mean(high, 0) && mean(low, 2) + 20.0 < mean(high, 2), "{id}: {} {}", mean(low, 2), mean(high, 2));
        assert!(mean(low, 1) > mean(high, 1), "{id}");
    }
    assert!(picture(METAL, 32).chunks_exact(4).all(|p| p[3] == 255) && picture(block::DIRT, 32).chunks_exact(4).all(|p| p[3] == 0));
}

#[test]
fn a_mean_goes_on_at_the_other_side() {
    let mut one = alloc::vec![0.0; 64];
    one[0] = 9.0;
    let out = soft(&one, 8, 1);
    for (x, y) in (0..8).flat_map(|y| (0..8).map(move |x| (x, y))) {
        let near = |v: usize| v <= 1 || v == 7;
        assert!((out[y * 8 + x] - if near(x) && near(y) { 1.0 } else { 0.0 }).abs() < 1e-4, "{x} {y}");
    }
}
