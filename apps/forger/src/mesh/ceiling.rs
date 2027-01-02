//! A shallow brass fitting in place of each intact municipal ceiling lamp.
//! The original cell still supplies the light and is the target for edits.
use super::{
    block, castle::cube, cells::Cells, emit_bottom_quad, facade, textures, Vec, World,
    FLOATS_PER_VERTEX,
};
use crate::land::city::FIELD;

pub(super) fn build(world: &World, cells: &mut Cells, cx: i32, cz: i32, out: &mut Vec<f32>) {
    const AXES: [[f32; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let (a, b) = (cx * 16, cz * 16);
    for c in &world.lines.cities {
        if !c.holds(a, b) {
            continue;
        }
        let (i, k) = (
            (a - c.corner[0]).div_euclid(FIELD),
            (b - c.corner[1]).div_euclid(FIELD),
        );
        let Some(h) = c.house(i, k) else { continue };
        if h.storeys < 4 {
            continue;
        }
        let y = c.lot(i, k) + 4;
        for x in a..a + 16 {
            for z in b..b + 16 {
                if world.get_block(x, y, z) != block::LAMP_ON
                    || world.modifications.contains_key(&(x, y, z))
                {
                    continue;
                }
                let u = x - c.corner[0] - i * FIELD - FIELD / 2;
                let v = z - c.corner[1] - k * FIELD - FIELD / 2;
                let roof = world.get_block(x, y + 1, z);
                if !h.covers(u, v)
                    || !block::is_solid(roof)
                    || block::is_glass(roof)
                    || world.get_block(x, y - 1, z) != block::AIR
                    || [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dz)| {
                        world.seen(x + dx, y, z + dz) != block::AIR
                    })
                {
                    continue;
                }
                cells.hide(x, y, z);
                emit_bottom_quad(out, &mut 0, x, y + 1, z, 1, 1, facade::cell(roof, 1));
                let at = |up| [x as f32 + 0.5, y as f32 + up, z as f32 + 0.5];
                cube(
                    out,
                    at(0.962),
                    AXES,
                    [0.34, 0.038, 0.34],
                    textures::METAL,
                    1.,
                );
                let start = out.len();
                cube(
                    out,
                    at(0.878),
                    AXES,
                    [0.285, 0.046, 0.285],
                    textures::LAMP_LIT,
                    1.,
                );
                for p in out[start..].chunks_exact_mut(FLOATS_PER_VERTEX) {
                    p[5] = 2.5;
                }
            }
        }
    }
}
