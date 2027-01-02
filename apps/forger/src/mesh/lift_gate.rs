//! Open lift doors on the west wall of a city core. The two leaves stay
//! entirely beside the shaft. Collision, stops and power belong to the blocks.
use super::{push_vertex, textures, Vec, World};
use crate::block::{Id, AIR, BATTERY, CONCRETE, LIFT};
use crate::land::city::FIELD;
use crate::math::V3;

const STOREY: i32 = 5;

/// The upper lift straddles the north/south chunk boundary. Let the chunk
/// containing the middle of the opening own the entire surround.
pub(super) fn build(world: &World, cx: i32, cz: i32, rooms: bool, out: &mut Vec<f32>) -> bool {
    let (x0, z0) = (cx * 16, cz * 16);
    for city in &world.lines.cities {
        if !city.holds(x0, z0) {
            continue;
        }
        let [a, b] = city.corner;
        let (i, k) = ((x0 - a).div_euclid(FIELD), (z0 - b).div_euclid(FIELD));
        let (x, z) = (a + i * FIELD + FIELD / 2, b + k * FIELD + FIELD / 2);
        if (x, z) != (x0, z0) {
            continue;
        }
        let Some(house) = city.house(i, k) else {
            continue;
        };
        let lifts = house.lifts();
        if lifts.is_empty() || !rooms {
            return !lifts.is_empty();
        }
        let lot = city.lot(i, k);
        for (index, &[u, base, v]) in lifts.iter().enumerate() {
            let end = lifts.get(index + 1).map_or(house.top(), |p| p[1]);
            let (ax, az) = (x + u, z + v);
            let unchanged = |x, y, z, id| {
                world.seen(x, y, z) == id && !world.modifications.contains_key(&(x, y, z))
            };
            if !unchanged(ax + 2, lot + base, az + 1, BATTERY)
                || !world.is_loaded(ax, az)
                || !world.is_loaded(ax, az + 1)
            {
                continue;
            }
            // An obstructed shaft cannot serve any of the landings above it.
            let mut next = base;
            for h in (base..=end).step_by(STOREY as usize) {
                if !(next..=h + 2).all(|n| {
                    let id = if n == base { LIFT } else { AIR };
                    (ax..=ax + 1).all(|x| (az..=az + 1).all(|z| unchanged(x, lot + n, z, id)))
                }) {
                    break;
                }
                next = h + 3;
                // The roof is an open stop, with no wall to carry a frame.
                if h == house.top() {
                    break;
                }
                let (wall, y) = (ax - 1, lot + h);
                let intact = (az - 1..=az + 2).all(|z| {
                    // The upper car shares one jamb with the lower at the transfer floor.
                    let lintel = house.cell([u - 1, h + 3, z - z0], 0);
                    let jamb = z < az || z > az + 1;
                    unchanged(wall, y, z, CONCRETE)
                        && (1..=2).all(|n| {
                            unchanged(wall, y + n, z, if jamb { CONCRETE } else { AIR })
                                && unchanged(wall - 1, y + n, z, AIR)
                        })
                        && unchanged(wall - 1, y + 3, z, AIR)
                        // The lower car's last door has no concrete lintel.
                        && lintel.is_some_and(|id| unchanged(wall, y + 3, z, id))
                });
                if intact {
                    gate(
                        out,
                        [wall as f32, (y + 1) as f32, (az + 1) as f32],
                        h / STOREY,
                        if v < 0 { -1.61 } else { 1.61 },
                    );
                }
            }
        }
        return true;
    }
    false
}

fn gate(out: &mut Vec<f32>, [x, y, z]: V3, floor: i32, button: f32) {
    // Looking east from the lobby, positive z points to the right.
    let mut plate = |u: f32, v: f32, w: f32, h: f32, depth: f32, tile: Id| {
        let (l, b, r, t) = textures::block_uv(tile);
        let light = if tile == textures::GLOW { 2.5 } else { 0.94 };
        for (i, j, s, q) in [
            (-1., -1., l, t),
            (1., -1., r, t),
            (1., 1., r, b),
            (-1., -1., l, t),
            (1., 1., r, b),
            (-1., 1., l, b),
        ] {
            push_vertex(
                out,
                [x - depth, y + v + j * h * 0.5, z + u + i * w * 0.5],
                (s, q),
                light,
                [-1., 0., 0.],
                0.,
            );
        }
    };
    use textures::{DARK, GLOW, METAL};
    for side in [-1., 1.] {
        plate(side * 1.21, 1., 0.42, 2., 0.012, DARK);
        plate(side * 1.21, 1., 0.34, 1.98, 0.022, METAL);
        plate(side * 1.12, 1., 0.025, 1.98, 0.03, DARK);
    }
    plate(0., 2.19, 2.84, 0.38, 0.012, METAL);
    plate(0., 2.19, 0.58, 0.31, 0.025, DARK);
    plate(button, 1.13, 0.21, 0.40, 0.015, DARK);
    plate(button, 1.13, 0.14, 0.14, 0.024, METAL);
    plate(button, 1.13, 0.09, 0.09, 0.036, GLOW);

    // Seven-segment floor number. Zero is the entrance, as in the lift core.
    const MASKS: [u8; 10] = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    for (place, digit) in [floor / 10, floor % 10].into_iter().enumerate() {
        let center = if place == 0 { -0.10 } else { 0.10 };
        for (bit, (i, j)) in [
            (0., 2.),
            (1., 1.),
            (1., -1.),
            (0., -2.),
            (-1., -1.),
            (-1., 1.),
            (0., 0.),
        ]
        .into_iter()
        .enumerate()
        {
            if MASKS[digit as usize] & (1 << bit) != 0 {
                let (w, h) = if i == 0. {
                    (0.096, 0.024)
                } else {
                    (0.024, 0.091)
                };
                plate(center + i * 0.058, 2.19 + j * 0.055, w, h, 0.04, GLOW);
            }
        }
    }
}
