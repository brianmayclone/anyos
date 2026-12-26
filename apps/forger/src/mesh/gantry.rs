//! Overhead line and substation: lattice masts with an arm over the track,
//! the wire that trains touch and the rope that carries it.

use super::furniture::Piece;
use super::textures::{self, COPPER_LIVE, DARK, METAL, RED};
use super::devices::beam;
use crate::block::{self, CONCRETE, HOPPER, SNOW};
use crate::math::*;
use crate::physics::overhead::{hanger, links};
use crate::world::World;

/// The rope over the wire at a mast, and between two of them.
const ROPE: f32 = 0.72;
const LOW: f32 = 0.24;
/// Half the thickness of wire and rope.
const WIRE: f32 = 0.014;

pub(super) fn mast(p: &mut Piece, world: &World, id: block::Id) {
    let head = block::gantry(id);
    let high = if head.is_some() { 0.9 } else { 1.0 };
    // Two rails of steel, with lattice between them.
    let foot = !matches!(block::item(world.get_block(p.cell[0], p.cell[1] - 1, p.cell[2])), block::GANTRY);
    if foot {
        p.part([0.3, 0.0, 0.3], [0.7, 0.12, 0.7], CONCRETE);
    }
    for (x, z) in [(0.38, 0.38), (0.57, 0.38), (0.38, 0.57), (0.57, 0.57)] {
        p.part([x, 0.0, z], [x + 0.05, high, z + 0.05], METAL);
    }
    let base = p.cell.map(|v| v as f32);
    let at = |x: f32, y: f32, z: f32| add(base, [x, y, z]);
    for i in 0..3 {
        let (a, b) = (i as f32 / 3.0 * high, (i + 1) as f32 / 3.0 * high);
        let (from, to) = if i % 2 == 0 { (0.4, 0.6) } else { (0.6, 0.4) };
        for side in [0.405, 0.595] {
            beam(p.out, at(from, a, side), at(to, b, side), 0.022, 0.022, METAL);
            beam(p.out, at(side, a, from), at(side, b, to), 0.022, 0.022, METAL);
        }
    }
    let Some(d) = head else { return };
    p.part([0.36, 0.86, 0.36], [0.64, 0.92, 0.64], METAL);
    let way = crate::physics::rail::AHEAD[d as usize & 3].map(|v| v as f32);
    let top = add(base, [0.5, 0.0, 0.5]);
    let Some(wire) = hanger(world, p.cell) else {
        // Nothing to hold here, the arm alone.
        beam(p.out, add(top, [0.0, 0.6, 0.0]), add(add(top, [0.0, 0.6, 0.0]), scale(way, 1.0)), 0.05, 0.05, METAL);
        return;
    };
    let rope = add(wire, [0.0, ROPE, 0.0]);
    // Insulators next to the mast, then the arm: a strut, a tube below it,
    // and the thin one that holds the wire.
    let joint = |y: f32, far: f32| {
        let mut q = add(top, scale(way, far));
        q[1] = y;
        q
    };
    let (up, low) = (rope[1] - 0.02, wire[1] + 0.16);
    for y in [up, low] {
        for i in 0..4 {
            let far = 0.16 + i as f32 * 0.045;
            beam(p.out, joint(y, far), joint(y, far + 0.026), 0.11, 0.11, RED);
        }
        beam(p.out, joint(y, 0.1), joint(y, 0.36), 0.04, 0.04, DARK);
    }
    beam(p.out, joint(low, 0.34), rope, 0.045, 0.045, METAL);
    beam(p.out, joint(up, 0.34), rope, 0.035, 0.035, METAL);
    let hold = add(wire, [0.0, 0.16, 0.0]);
    beam(p.out, joint(low, 0.34), add(hold, scale(way, 0.25)), 0.03, 0.03, METAL);
    beam(p.out, add(hold, scale(way, 0.25)), wire, 0.024, 0.024, METAL);
    // Every mast draws the half of the wires that is nearer to it.
    const PIECES: i32 = 8;
    for (_, far) in links(world, p.cell) {
        let hang = |i: i32| {
            let t = i as f32 / (PIECES * 2) as f32;
            let q = add(wire, scale(sub(far, wire), t));
            // The rope hangs through, the wire below it stays level.
            (q, add(q, [0.0, LOW + (ROPE - LOW) * (1.0 - 4.0 * t * (1.0 - t)), 0.0]))
        };
        for i in 0..PIECES {
            let ((a, ra), (b, rb)) = (hang(i), hang(i + 1));
            beam(p.out, a, b, WIRE, WIRE * 2.0, COPPER_LIVE);
            beam(p.out, ra, rb, WIRE, WIRE * 2.0, DARK);
            if i % 2 == 1 {
                // Not quite upright, a beam needs a side.
                beam(p.out, a, add(ra, [0.01, 0.0, 0.01]), WIRE * 0.6, WIRE, DARK);
            }
        }
    }
}

/// A transformer with cooling ribs and insulators, and the cable to the next
/// mast.
pub(super) fn substation(p: &mut Piece, world: &World, live: bool) {
    p.part([0.0, 0.0, 0.0], [1.0, 0.1, 1.0], CONCRETE);
    p.part([0.18, 0.1, 0.24], [0.82, 0.66, 0.76], HOPPER);
    p.part([0.14, 0.66, 0.2], [0.86, 0.71, 0.8], DARK);
    for i in 0..7 {
        let x = 0.21 + i as f32 * 0.09;
        for (a, b) in [(0.1, 0.24), (0.76, 0.9)] {
            p.part([x, 0.16, a], [x + 0.03, 0.6, b], HOPPER);
        }
    }
    // Oil runs along the top, over the ribs.
    p.part([0.62, 0.82, 0.3], [0.8, 0.96, 0.7], METAL);
    p.part([0.69, 0.71, 0.45], [0.73, 0.82, 0.55], DARK);
    for z in [0.32, 0.5, 0.68] {
        for i in 0..4 {
            let (y, r) = (0.71 + i as f32 * 0.055, if i % 2 == 0 { 0.055 } else { 0.035 });
            p.part([0.32 - r, y, z - r], [0.32 + r, y + 0.055, z + r], if i % 2 == 0 { RED } else { SNOW });
        }
        p.part([0.3, 0.93, z - 0.02], [0.34, 0.99, z + 0.02], COPPER_LIVE);
    }
    // A plate with a bolt on it, and a lamp that says whether it works.
    p.part([0.812, 0.3, 0.42], [0.828, 0.46, 0.58], textures::SHIRT + 2);
    p.part([0.826, 0.34, 0.48], [0.832, 0.42, 0.5], DARK);
    p.shape([0.82, 0.52, 0.47], [0.835, 0.58, 0.53], if live { textures::GLOW } else { DARK }, 0.0, if live { 2.4 } else { 0.4 });
    let base = p.cell.map(|v| v as f32);
    let from = add(base, [0.32, 0.98, 0.5]);
    let near = world.gantries.keys().filter(|c| (0..3).all(|i| (c[i] - p.cell[i]).abs() <= 8)).min_by_key(|c| (0..3).map(|i| (c[i] - p.cell[i]).pow(2)).sum::<i32>());
    let Some(to) = near.map(|c| [c[0] as f32 + 0.5, c[1] as f32 + 0.88, c[2] as f32 + 0.5]) else { return };
    let long = length(sub(to, from));
    let hang = |i: i32| {
        let t = i as f32 / 8.0;
        add(add(from, scale(sub(to, from), t)), [0.0, -long * 0.05 * 4.0 * t * (1.0 - t), 0.0])
    };
    (0..8).for_each(|i| beam(p.out, hang(i), hang(i + 1), 0.04, 0.04, DARK));
}
