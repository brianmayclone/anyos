//! Replace intact municipal lamp columns in the mesh only. The blocks still
//! carry the light, can be removed, and remain the source of the save game.
use super::{block, cells::Cells, ground::Ground, push_vertex, textures, Vec, World};
use crate::land::city::{FIELD, SIDE};
use crate::math::{normalize, sin_cos};
use core::f32::consts::TAU;

pub(super) fn build(
    world: &World,
    cells: &mut Cells,
    [x0, z0]: [i32; 2],
    high: i32,
    ground: &Ground,
    far: bool,
    out: &mut Vec<f32>,
) {
    let mut visit = |[x, z]: [i32; 2], ford: bool| {
        if !(x0..x0 + 16).contains(&x) || !(z0..z0 + 16).contains(&z) {
            return;
        }
        for y in (1..high - 4).rev() {
            let lamp = cells.get(x, y + 4, z);
            if !(lamp == block::LAMP_ON || ford && lamp == block::LANTERN)
                || !intact(cells, x, y, z, ford)
                || (0..=4).any(|n| world.modifications.contains_key(&(x, y + n, z)))
            {
                continue;
            }
            for i in 1..=4 {
                cells.hide(x, y + i, z);
            }
            let (x, z) = (x as f32 + 0.5, z as f32 + 0.5);
            let base = ground.height(x, y, z);
            if far {
                column::<4>(out, x, base, z, &FAR);
            } else {
                column::<6>(out, x, base, z, &NEAR);
            }
            break;
        }
    };
    for city in &world.lines.cities {
        let [a, b] = [x0 - city.corner[0], z0 - city.corner[1]];
        if ![a, b].iter().all(|v| (0..FIELD * SIDE).contains(v)) {
            continue;
        }
        // City::pave sets two posts per chunk. Fields start on chunk
        // boundaries and the opposite sidewalk mirrors these two offsets.
        let step = |at: i32, offset: i32| {
            if at % FIELD == 0 {
                offset
            } else {
                FIELD / 2 - 1 - offset
            }
        };
        for (u, v) in [(2, 10), (10, 2)] {
            visit([x0 + step(a, u), z0 + step(b, v)], false);
        }
    }
    // Identify posts by their actual blocks, even when the square changes
    // layout. Bridge lanterns lack the three fence sections and paving.
    if let Some(town) = &world.lines.ford {
        if town.era() >= 2 && (town.lives(x0, z0) || town.lives(x0 + 15, z0 + 15)) {
            for x in x0..x0 + 16 {
                for z in z0..z0 + 16 {
                    if matches!(
                        world.get_block(x, town.pos[1] + 4, z),
                        block::LANTERN | block::LAMP_ON
                    ) {
                        visit([x, z], true);
                    }
                }
            }
        }
    }
}

fn intact(c: &Cells, x: i32, y: i32, z: i32, ford: bool) -> bool {
    let paving = |id| {
        matches!(id, block::LIMESTONE | block::CONCRETE)
            || ford
                && matches!(
                    id,
                    block::GRAVEL | block::COBBLESTONE | block::BRICK | block::GREEN_GLASS
                )
    };
    if !paving(c.get(x, y, z))
        || c.get(x, y - 1, z) != block::COBBLESTONE
        || c.get(x, y + 5, z) != block::AIR
        || !(1..=3).all(|n| c.get(x, y + n, z) == block::FENCE)
    {
        return false;
    }
    // A player's extension to a fence must still have something to meet.
    [(0, 1), (0, -1), (1, 0), (-1, 0)].iter().all(|&(i, j)| {
        (1..=4).all(|n| {
            let next = c.get(x + i, y + n, z + j);
            next == block::AIR
                || block::is_leaves(next)
                || n == 1 && (next == block::BASALT || paving(next))
        })
    })
}

// Height, radius and material of the band leading up to this ring.
// A cast foot, tapering stem, flared socket, lantern and peaked cap.
type Ring = (f32, f32, block::Id);
const IRON: block::Id = block::BASALT;
const NEAR: [Ring; 10] = [
    (-0.16, 0.19, IRON),
    (0.12, 0.18, IRON),
    (0.18, 0.11, IRON),
    (0.59, 0.092, IRON),
    (0.66, 0.065, IRON),
    (3.04, 0.049, IRON),
    (3.20, 0.18, IRON),
    (3.73, 0.26, textures::LAMP_LIT),
    (3.76, 0.31, IRON),
    (3.96, 0.0, IRON),
];
const FAR: [Ring; 4] = [
    (-0.16, 0.13, IRON),
    (3.20, 0.09, IRON),
    (3.73, 0.32, textures::LAMP_LIT),
    (3.96, 0.0, IRON),
];

fn column<const N: usize>(out: &mut Vec<f32>, x: f32, y: f32, z: f32, rings: &[Ring]) {
    let rim: [_; N] = core::array::from_fn(|i| sin_cos((i as f32 + 0.5) * TAU / N as f32));
    for pair in rings.windows(2) {
        let (low, r, _) = pair[0];
        let (high, s, id) = pair[1];
        // The facade shaders switch all street lights together at sunset.
        let (light, phase) = if id == textures::LAMP_LIT {
            (2.5, -4.5)
        } else {
            (0.84, 0.0)
        };
        let (u, v, w, t) = textures::block_uv(id);
        for i in 0..N {
            let (az, ax) = rim[i];
            let (bz, bx) = rim[(i + 1) % N];
            let a = [x + r * ax, y + low, z + r * az];
            let b = [x + r * bx, y + low, z + r * bz];
            let c = [x + s * ax, y + high, z + s * az];
            let d = [x + s * bx, y + high, z + s * bz];
            let n = normalize([
                (bz - az) * (high - low),
                (r - s) * (ax * bz - az * bx),
                (ax - bx) * (high - low),
            ]);
            let mut vertex = |p, uv| push_vertex(out, p, uv, light, n, phase);
            vertex(a, (u, t));
            vertex(c, (u, v));
            vertex(b, (w, t));
            if s > 0.0 {
                vertex(b, (w, t));
                vertex(c, (u, v));
                vertex(d, (w, v));
            }
        }
    }
}

#[test]
fn ford_posts_follow_the_street_and_square_but_leave_edits_alone() {
    for age in [2.8, 3.8, 4.8, 5.8] {
        let mut world = World::with_land(44, crate::land::NEWEST);
        world.found_cities(&Vec::new());
        let mut town = (**world.lines.ford.as_ref().unwrap()).clone();
        town.grow(age);
        let y = town.pos[1];
        let head = if town.era() == 2 {
            block::LANTERN
        } else {
            block::LAMP_ON
        };
        let street = town.world([10, 125]);
        let square = town.world([13, 47]);
        world.lines.ford = Some(town.into());
        for [x, z] in [street, square] {
            let (cx, cz) = (x >> 4, z >> 4);
            world.generate_chunk(cx, cz);
            let high = world.chunks.get(&(cx, cz)).unwrap().max_y + 1;
            let ground = Ground::new(&world, cx, cz);
            assert_eq!(world.get_block(x, y + 4, z), head);
            for (far, edited) in [(false, false), (true, false), (false, true)] {
                if edited {
                    world.modifications.insert((x, y + 2, z), block::FENCE);
                }
                let mut cells = Cells::new(&world, cx, cz, high);
                let mut out = Vec::new();
                build(
                    &world,
                    &mut cells,
                    [cx * 16, cz * 16],
                    high as i32,
                    &ground,
                    far,
                    &mut out,
                );
                for up in 1..=4 {
                    assert_eq!(cells.may_show(x, y + up, z, 0), edited);
                }
                let lit = out.chunks_exact(super::FLOATS_PER_VERTEX).any(|p| {
                    (p[0] - x as f32 - 0.5).abs() < 0.5
                        && (p[2] - z as f32 - 0.5).abs() < 0.5
                        && p[5] == 2.5
                        && p[9] == -4.5
                });
                assert_eq!(lit, !edited);
            }
        }
    }
}
