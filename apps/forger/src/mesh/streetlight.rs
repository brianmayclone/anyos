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
    let mut visit = |[x, z]: [i32; 2], era: u8| {
        let ford = era >= 2;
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
            let rings = profile(era, far);
            if far {
                column::<4>(out, x, base, z, rings);
            } else {
                column::<6>(out, x, base, z, rings);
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
            visit([x0 + step(a, u), z0 + step(b, v)], 0);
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
                        visit([x, z], town.era());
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

// The city and gaslit ford keep the cast lantern. Later the market gets
// a milk-glass globe, a flat reflector, then a pair of tall luminous bands.
// The distant outlines keep the same light span with just three segments.
fn profile(era: u8, far: bool) -> &'static [Ring] {
    const GLOBE: [Ring; 7] = [
        NEAR[0],
        NEAR[2],
        (3.09, 0.06, IRON),
        (3.19, 0.24, textures::LAMP_LIT),
        (3.43, 0.36, textures::LAMP_LIT),
        (3.67, 0.24, textures::LAMP_LIT),
        (3.77, 0.0, textures::LAMP_LIT),
    ];
    const DISC: [Ring; 6] = [
        NEAR[0],
        NEAR[2],
        (3.48, 0.055, IRON),
        (3.65, 0.46, textures::LAMP_LIT),
        (3.73, 0.46, IRON),
        (3.82, 0.0, IRON),
    ];
    const BEACON: [Ring; 8] = [
        NEAR[0],
        NEAR[2],
        (2.76, 0.1, IRON),
        (3.18, 0.17, textures::LAMP_LIT),
        (3.33, 0.17, IRON),
        (3.84, 0.17, textures::LAMP_LIT),
        (3.89, 0.18, IRON),
        (3.97, 0.0, IRON),
    ];
    const ROUND: [Ring; 4] = [FAR[0], GLOBE[2], GLOBE[4], GLOBE[6]];
    const FLAT: [Ring; 4] = [FAR[0], DISC[2], DISC[3], DISC[5]];
    const TALL: [Ring; 4] = [FAR[0], BEACON[2], BEACON[5], BEACON[7]];
    match (era, far) {
        (3, false) => &GLOBE,
        (3, true) => &ROUND,
        (4, false) => &DISC,
        (4, true) => &FLAT,
        (5, false) => &BEACON,
        (5, true) => &TALL,
        (_, false) => &NEAR,
        (_, true) => &FAR,
    }
}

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

#[test]
fn ford_lamp_silhouettes_change_without_adding_triangles() {
    for far in [false, true] {
        let span = |era| {
            let rings = profile(era, far);
            let mut out = Vec::new();
            if far {
                column::<4>(&mut out, 0., 0., 0., rings);
            } else {
                column::<6>(&mut out, 0., 0., 0., rings);
            }
            assert!(out.len() <= (if far { 20 } else { 102 }) * 3 * super::FLOATS_PER_VERTEX);
            out.chunks_exact(super::FLOATS_PER_VERTEX)
                .filter(|v| v[9] == -4.5 && v[5] == 2.5)
                .fold((4.0_f32, 0.0_f32), |(lo, hi), v| {
                    (lo.min(v[1]), hi.max(v[1]))
                })
        };
        let [gas, globe, disc, beacon] = [2, 3, 4, 5].map(span);
        assert_eq!(gas, span(0));
        assert!(beacon.0 < globe.0 && globe.0 < gas.0 && gas.0 < disc.0);
        assert!(disc.1 > disc.0 && beacon.1 > globe.1 && globe.1 > gas.1);
    }
}
