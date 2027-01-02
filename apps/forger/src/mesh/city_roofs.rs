//! A tiled slope on each side of the ridge of a low city house. The ridge
//! follows a chunk edge. The two chunks along it agree on the whole slope,
//! including whether the player has replaced any part of it.
use super::push_vertex;
use crate::{
    block::{self, Id},
    land::{building::House, city::FIELD},
    math::{cross, dot, normalize, sub, V3},
    textures,
    world::World,
};
use alloc::vec::Vec;

struct Slope {
    origin: [i32; 3],
    west: bool,
    north: bool,
    width: i32,
    length: i32,
    ridge: f32,
}

impl Slope {
    // The top of the parapet is two cells above the last slab. A timber
    // plate above it leaves two clear cells even beside the outer wall.
    fn height(&self, run: f32) -> f32 {
        self.ridge - (self.ridge - 4.28) * run / self.width as f32
    }

    fn intact(&self, world: &World, house: &House) -> bool {
        let [x, y, z] = self.origin;
        let [w, d] = house.half;
        let across = if self.west { -w - 1..0 } else { 0..w + 2 };
        for u in across {
            let run = if self.west { -1 - u } else { u };
            let high = (self.height(run as f32) + 0.2) as i32;
            for v in -d - 1..=d + 1 {
                let inside = house.covers(u, v);
                // The eaves also give way to a player's extension. Do
                // not require any particular material in the yard below.
                for dy in (if inside { 0 } else { 2 })..=high {
                    let p = (x + u, y + dy, z + v);
                    // Low roof slabs and parapets are independent of the paint seed.
                    let expected = if inside && dy <= 1 {
                        house
                            .cell([u, house.top() + dy, v], 0)
                            .unwrap_or(block::AIR)
                    } else {
                        block::AIR
                    };
                    if world.seen(p.0, p.1, p.2) != expected || world.modifications.contains_key(&p)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    // Work outwards from the ridge and from the middle of the house.
    // Neighbouring lots may be thousands of units from the world origin.
    fn face(&self, out: &mut Vec<f32>, points: [V3; 4], normal: V3, tile: Id) {
        let sx = if self.west { -1. } else { 1. };
        let sz = if self.north { -1. } else { 1. };
        let [x, y, z] = self.origin.map(|c| c as f32);
        let pos = points.map(|[u, h, v]| [x + sx * u, y + h, z + sz * v]);
        let n = normalize([sx * normal[0], normal[1], sz * normal[2]]);
        let forward = dot(cross(sub(pos[1], pos[0]), sub(pos[2], pos[0])), n) > 0.;
        let (u, v, r, b) = textures::block_uv(tile);
        let uv = [(-u, v), (-r, v), (-r, b), (-u, b)];
        let order = if forward {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        for k in order {
            push_vertex(out, pos[k], uv[k], 0.94, n, 0.);
        }
    }

    fn draw(&self, out: &mut Vec<f32>, far: bool) {
        let w = self.width as f32;
        let d = self.length as f32;
        let eave = w + 0.36;
        let end = d + 0.28;
        let at = |r| self.height(r);
        let up = [self.ridge - 4.28, w, 0.];
        // The stairs occupy u=-3,-2 and v=-3..2. Keep the two landing
        // cells clear as well, including on the distant version.
        let opening = if self.north { 3. } else { 4. };
        let sheet = |out: &mut Vec<f32>, a: f32, b: f32, c: f32, d: f32| {
            let panels = |size: f32| {
                if far {
                    1
                } else {
                    (size / 2.0 + 0.5).max(1.) as i32
                }
            };
            let (cols, rows) = (panels(d - c), panels(b - a));
            for i in 0..cols {
                let along = |k: i32| c + (d - c) * k as f32 / cols as f32;
                let (l, r) = (along(i), along(i + 1));
                for j in 0..rows {
                    let run = |k: i32| a + (b - a) * k as f32 / rows as f32;
                    let (p, q) = (run(j), run(j + 1));
                    self.face(
                        out,
                        [[p, at(p), l], [p, at(p), r], [q, at(q), r], [q, at(q), l]],
                        up,
                        block::BRICK,
                    );
                }
            }
            if !far {
                let bottom = |r, v| [r, at(r) - 0.12, v];
                self.face(
                    out,
                    [bottom(a, c), bottom(a, d), bottom(b, d), bottom(b, c)],
                    up.map(|x| -x),
                    block::WOOD_PLANKS,
                );
            }
        };
        if self.west {
            sheet(out, 0., 1., 0., opening);
            sheet(out, 3., eave, 0., opening);
            sheet(out, 0., eave, opening, end);
        } else {
            sheet(out, 0., eave, 0., end);
        }
        let board = |out: &mut Vec<f32>, r: f32, l: f32, t: f32, low: f32, high: f32, side: f32| {
            self.face(
                out,
                [[r, low, l], [r, low, t], [r, high, t], [r, high, l]],
                [side, 0., 0.],
                block::WOOD_PLANKS,
            );
        };
        let gable = [[0., 2., d], [w, 2., d], [w, at(w), d], [0., at(0.), d]];
        board(out, w, 0., d, 2., at(w), 1.);
        board(out, eave, 0., end, at(eave) - 0.19, at(eave), 1.);
        self.face(out, gable, [0., 0., 1.], block::WOOD_PLANKS);
        if far {
            return;
        }
        // From the landing the player can see the inside of both walls.
        self.face(out, gable, [0., 0., -1.], block::WOOD_PLANKS);
        board(out, w, 0., d, 2., at(w), -1.);
        // Fascia on the verge, a raised clay ridge cap and a timber
        // lining to the opening. Neither slope depends on the other.
        let verge = |out: &mut Vec<f32>, l: f32, r: f32, z: f32, side: f32| {
            self.face(
                out,
                [
                    [l, at(l) - 0.19, z],
                    [r, at(r) - 0.19, z],
                    [r, at(r), z],
                    [l, at(l), z],
                ],
                [0., 0., side],
                block::WOOD_PLANKS,
            );
        };
        verge(out, 0., eave, end, 1.);
        self.face(
            out,
            [
                [0., at(0.) + 0.13, 0.],
                [0., at(0.) + 0.13, end],
                [0.20, at(0.20), end],
                [0.20, at(0.20), 0.],
            ],
            [at(0.) + 0.13 - at(0.20), 0.20, 0.],
            block::BRICK,
        );
        if self.west {
            board(out, 1., 0., opening, at(1.) - 0.19, at(1.), 1.);
            board(out, 3., 0., opening, at(3.) - 0.19, at(3.), -1.);
            verge(out, 1., 3., opening, -1.);
        }
    }
}

pub(super) fn build(world: &World, cx: i32, cz: i32, far: bool, out: &mut Vec<f32>) {
    let (x0, z0) = (cx * 16, cz * 16);
    for city in &world.lines.cities {
        if !city.holds(x0, z0) {
            continue;
        }
        let [a, b] = city.corner;
        let (i, k) = ((x0 - a).div_euclid(FIELD), (z0 - b).div_euclid(FIELD));
        let Some(house) = city.house(i, k) else {
            continue;
        };
        if !(1..=2).contains(&house.storeys) {
            continue;
        }
        let (x, z) = (a + i * FIELD + FIELD / 2, b + k * FIELD + FIELD / 2);
        let [w, d] = house.half;
        let slope = Slope {
            origin: [x, city.lot(i, k) + house.top(), z],
            west: x0 < x,
            north: z0 < z,
            width: w + i32::from(x0 >= x),
            length: d + i32::from(z0 >= z),
            ridge: 4.28 + 0.54 * (w as f32 + 0.5),
        };
        if slope.intact(world, &house) {
            slope.draw(out, far);
        }
        return;
    }
}
