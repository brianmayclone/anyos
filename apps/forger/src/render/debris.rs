//! What a block breaks into: stone into chunks with sharp edges, wood into
//! splinters, earth into lumps, plants into torn leaves, glass into shards.
//! Every piece has its own shape, which follows from its number.

use alloc::vec::Vec;

use crate::block::{self, MaterialKind};
use crate::math::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Piece {
    Chunk,
    Splinter,
    Lump,
    Leaf,
    Shard,
}

pub fn piece(id: block::Id) -> Piece {
    if block::is_glass(id) || matches!(id, block::CRYSTAL | block::CAVE_ICE | block::ICICLE | block::OBSIDIAN) {
        return Piece::Shard;
    }
    match block::material_kind(id) {
        MaterialKind::Wood => Piece::Splinter,
        MaterialKind::Dirt => Piece::Lump,
        MaterialKind::Plant => Piece::Leaf,
        _ => Piece::Chunk,
    }
}

/// How much of a cloud a material leaves behind, from none to one.
pub fn dust(id: block::Id) -> f32 {
    match piece(id) {
        Piece::Lump => 1.0,
        Piece::Chunk if block::material_kind(id) == MaterialKind::Stone => 0.8,
        Piece::Splinter => 0.35,
        _ => 0.0,
    }
}

/// A corner: its place, the way it looks, and its place on the picture from
/// zero to one.
pub type Corner = (V3, V3, [f32; 2]);

/// Triangles of a piece around its middle. None reaches farther than twice
/// `half`, which is half of its size.
pub fn shape(kind: Piece, number: u32, half: f32) -> Vec<Corner> {
    let mut random = Random(number.wrapping_mul(0x9E37_79B9) | 1);
    (0..3).for_each(|_| _ = random.next());
    // How the piece differs from a ball.
    let form = match kind {
        Piece::Chunk => [0.75 + 0.5 * random.unit(), 0.6 + 0.4 * random.unit(), 0.75 + 0.5 * random.unit()],
        Piece::Splinter => [0.16 + 0.1 * random.unit(), 0.14 + 0.08 * random.unit(), 1.5 + 0.45 * random.unit()],
        Piece::Lump => [0.7 + 0.25 * random.unit(), 0.55 + 0.25 * random.unit(), 0.7 + 0.25 * random.unit()],
        Piece::Leaf => [0.9 + 0.4 * random.unit(), 0.0, 0.5 + 0.3 * random.unit()],
        Piece::Shard => [0.9 + 0.7 * random.unit(), 0.09, 0.7 + 0.6 * random.unit()],
    };
    let rough = match kind {
        Piece::Chunk => 0.45,
        Piece::Splinter => 0.35,
        Piece::Lump => 0.18,
        Piece::Leaf | Piece::Shard => 0.5,
    };
    // Poles and a belt of five, or what lies flat on a table.
    let round = 5;
    let belt: Vec<V3> = (0..round)
        .map(|i| {
            let (s, c) = sin_cos((i as f32 + (random.unit() - 0.5) * 0.7) / round as f32 * core::f32::consts::TAU);
            let far = 1.0 - rough * random.unit();
            [c * far * form[0] * half, (random.unit() - 0.5) * 0.5 * form[1] * half, s * far * form[2] * half]
        })
        .collect();
    let pole = |up: f32, random: &mut Random| [random.around(0.3) * form[0] * half, up * form[1] * half * (1.0 - 0.3 * random.unit()), random.around(0.3) * form[2] * half];
    let (top, bottom) = (pole(1.0, &mut random), pole(-1.0, &mut random));
    let mut out = Vec::with_capacity(round * 6);
    for i in 0..round {
        let (a, b) = (belt[i], belt[(i + 1) % round]);
        for t in [[top, b, a], [bottom, a, b]] {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            if dot(n, n) < 1e-14 {
                continue;
            }
            let n = normalize(n);
            // The picture goes on over the edges, a piece shows a part of it.
            let side = |p: V3| if n[1].abs() > 0.6 { [p[0], p[2]] } else if n[0].abs() > n[2].abs() { [p[2], p[1]] } else { [p[0], p[1]] };
            out.extend(t.map(|p| (p, n, side(p).map(|v| (0.5 + v * 1.6).clamp(0.02, 0.98)))));
        }
    }
    out
}

#[test]
fn pieces_are_closed_and_look_outwards() {
    for kind in [Piece::Chunk, Piece::Splinter, Piece::Lump, Piece::Shard, Piece::Leaf] {
        for number in 0..200 {
            let half = 0.05;
            let all = shape(kind, number, half);
            assert!(all.len() >= 24 && all.len() % 3 == 0, "{kind:?} {number}: {}", all.len());
            for t in all.chunks_exact(3) {
                let n = cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0));
                assert!(dot(n, t[0].1) > 0.0);
                assert!(t.iter().all(|c| length(c.0) <= half * 2.0 && c.2.iter().all(|v| (0.0..=1.0).contains(v))));
            }
            // All faces together enclose it, so nothing is left over.
            let sum = all.chunks_exact(3).fold([0.0; 3], |s, t| add(s, cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0))));
            assert!(length(sum) < 1e-5, "{kind:?} {number}");
        }
    }
    let long = |k: Piece| shape(k, 7, 0.05).iter().map(|c| length(c.0)).fold(0.0, f32::max);
    assert!(long(Piece::Splinter) > long(Piece::Lump) * 1.4);
}

#[test]
fn every_material_has_its_own_pieces() {
    for (id, kind) in [(block::STONE, Piece::Chunk), (block::WOOD_LOG, Piece::Splinter), (block::WOOD_PLANKS, Piece::Splinter), (block::DIRT, Piece::Lump), (block::SAND, Piece::Lump), (block::LEAVES, Piece::Leaf), (block::GLASS, Piece::Shard), (block::BRICK, Piece::Chunk)] {
        assert_eq!(piece(id), kind, "{}", block::name(id));
    }
    assert!(dust(block::SAND) > dust(block::WOOD_LOG) && dust(block::GLASS) == 0.0 && dust(block::LEAVES) == 0.0);
}
