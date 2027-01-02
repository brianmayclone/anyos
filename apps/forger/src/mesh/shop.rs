//! An entrance canopy and shop sign anchored to an intact lintel.
//! The whole sign belongs to the chunk containing the centre of the door.
use super::{castle::cube, letters, textures};
use crate::{block, land::city::FIELD, world::World};
use alloc::vec::Vec;

pub(super) fn build(world: &World, cx: i32, cz: i32, out: &mut Vec<f32>) {
    const AXES: [[f32; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for city in &world.lines.cities {
        let [a, b] = city.corner;
        let x = cx * 16;
        if (x - a).rem_euclid(FIELD) != FIELD / 2 || !city.holds(x, cz * 16) {
            continue;
        }
        let (i, k) = ((x - a).div_euclid(FIELD), (cz * 16 - b).div_euclid(FIELD));
        let Some(h) = city.house(i, k) else { continue };
        let z = b + k * FIELD + FIELD / 2 - h.half[1];
        if z >> 4 != cz || h.storeys == 1 {
            continue;
        }
        let y = city.lot(i, k);
        // Keep a player-built porch, closed door or replacement sign intact.
        if (-1..=1).any(|u| {
            world.get_block(x + u, y + 4, z) != h.wall
                || (1..=3).any(|v| world.get_block(x + u, y + v, z) != block::AIR)
        }) || (-3..=3).any(|u| {
            // The sign sits against the wall. Only the valance
            // reaches down into the fourth cell, two out from the wall.
            (4..=5).any(|v| world.get_block(x + u, y + v, z - 1) != block::AIR)
                || (3..=4).any(|v| world.get_block(x + u, y + v, z - 2) != block::AIR)
        }) {
            continue;
        }
        let (x, y, z) = (x as f32 + 0.5, y as f32, z as f32);
        let style = (i + 3 * k).rem_euclid(4) as usize;
        let cloth = [
            textures::RED,
            textures::SHIRT,
            textures::DARK,
            textures::TROUSERS,
        ][style];
        // Canvas falls away from the building with a scalloped valance.
        let tilt = [[1., 0., 0.], [0., 0.981, -0.196], [0., 0.196, 0.981]];
        for j in -5..=5 {
            let at = x + j as f32 * 0.52;
            let tile = if j % 2 == 0 { textures::WOOL } else { cloth };
            cube(
                out,
                [at, y + 4.25, z - 0.90],
                tilt,
                [0.26, 0.045, 0.93],
                tile,
                1.,
            );
            cube(
                out,
                [at, y + 3.99, z - 1.80],
                AXES,
                [0.26, 0.12, 0.035],
                tile,
                1.,
            );
        }
        let title = ["Canto", "Atlas", "Linde", "Berg"][style];
        cube(
            out,
            [x, y + 5.0, z - 0.12],
            AXES,
            [1.96, 0.48, 0.11],
            textures::DARK,
            1.,
        );
        for dy in [-0.46, 0.46] {
            cube(
                out,
                [x, y + 5.0 + dy, z - 0.24],
                AXES,
                [1.99, 0.025, 0.03],
                textures::STRAW,
                1.,
            );
        }
        letters::carve(
            out,
            title,
            0.72,
            [x, y + 4.97, z - 0.245],
            [[-1., 0., 0.], [0., 1., 0.], [0., 0., -1.]],
        );
    }
}
