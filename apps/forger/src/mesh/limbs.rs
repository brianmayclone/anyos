//! Joined rings of bark along the load-bearing arms of an oak.
use super::{block, push_vertex, textures, Vec};
use crate::math::*;
use core::f32::consts::TAU;

const TAPER: [f32; 4] = [1.18, 0.90, 0.64, 0.34];
const SIDES: usize = 8;

/// Transport the bark seam around each elbow. Each joint has a single
/// ring, so the outside of a bend never cracks open.
pub(super) fn arm(out: &mut Vec<f32>, path: [V3; 4], radius: f32) {
    let (u, v, s, t) = textures::block_uv(block::WOOD_LOG);
    let mut across = [1., 0., 0.];
    let rings = core::array::from_fn::<_, 4, _>(|j| {
        let axis = normalize(sub(path[(j + 1).min(3)], path[j.saturating_sub(1)]));
        if dot(axis, across).abs() > 0.98 {
            across = if axis[1].abs() < 0.8 { [0., 1., 0.] } else { [0., 0., 1.] };
        }
        let side = normalize(cross(axis, across));
        across = cross(side, axis);
        let r = radius * TAPER[j];
        core::array::from_fn::<_, SIDES, _>(|i| {
            let (a, b) = sin_cos(i as f32 * TAU / SIDES as f32);
            let normal = add(scale(across, b), scale(side, a));
            let x = i.min(SIDES - i) as f32 * 2.0 / SIDES as f32;
            (add(path[j], scale(normal, r)), normal, -(u + (s - u) * x))
        })
    });
    // A pruned limb can end in clear air.
    let axis = normalize(sub(path[3], path[2]));
    for i in 0..SIDES {
        for p in [path[3], rings[3][i].0, rings[3][(i + 1) % SIDES].0] {
            push_vertex(out, p, (-(u + s) * 0.5, (v + t) * 0.5), 0.9, axis, 0.0);
        }
    }
    for pair in rings.windows(2) {
        for i in 0..SIDES {
            let k = (i + 1) % SIDES;
            for (row, col) in [(0,i), (0,k), (1,i), (1,i), (0,k), (1,k)] {
                let (p, n, x) = pair[row][col];
                push_vertex(out, p, (x, if row == 0 { t } else { v }), 0.93, n, 0.0);
            }
        }
    }
}

/// Test the three sections independently, including their bark. In particular
/// the first elbow lies below the leaf cells checked by the crown ray.
pub(super) fn clear<const N: usize>(world: &super::World, path: [V3; N], radius: f32) -> bool {
    for (j, section) in path.windows(2).enumerate() {
        let r = radius * TAPER[j];
        let axis = |k: usize| {
            let a = section[0][k];
            let b = section[1][k];
            floor(a.min(b) - r) as i32..=floor(a.max(b) + r) as i32
        };
        for x in axis(0) {
            for z in axis(2) {
                for y in axis(1) {
                    let id = world.get_block(x, y, z);
                    // An edited gap below the canopy is a pruning cut.
                    if !block::is_leaves(id) && (!matches!(id, block::AIR | block::WOOD_LOG)
                        || world.modifications.contains_key(&(x, y, z))) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

#[test]
fn lower_elbow_avoids_the_wall_below_the_leaves() {
    let mut scene = super::World::new(0);
    scene.chunks.insert((0, 0), crate::world::Chunk::new());
    let path = [[8.5, 6.8, 8.5], [9.25, 7.3, 8.5], [9.8, 8.9, 8.5], [10.1, 10.2, 8.5]];
    assert!(clear(&scene, path, 0.14));
    scene.set_block(9, 7, 8, block::LEAVES);
    assert!(clear(&scene, path, 0.14));
    scene.set_block(9, 7, 8, block::AIR);
    assert!(!clear(&scene, path, 0.14));
    scene.set_block(9, 7, 8, block::STONE);
    assert!(!clear(&scene, path, 0.14));
    scene.set_block(9, 7, 8, block::WOOD_LOG);
    assert!(!clear(&scene, path, 0.14));
}
