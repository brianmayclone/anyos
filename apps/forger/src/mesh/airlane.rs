//! A street circuit that takes to the air in the last era. This is local scenery,
//! like swifts over a roof. It never writes vehicles into the saved world.
#[path = "airlane/rails.rs"]
mod rails;
#[path = "airlane/vehicles.rs"]
mod vehicles;
use super::{block, castle::quad, textures, Vec, World, FLOATS_PER_VERTEX};
use crate::{
    land::ford::{Ford, SIDE},
    math::{add, cross, dot, normalize, scale, sin_cos, sub, Turn, V3},
};
use core::f32::consts::TAU;

// Ford::pave has two avenues at v=27 and 129, crossed by streets
// at u=±SIDE. Both lanes round the same four centres, two blocks to
// either side of the road axis. The bend stays over the intersection.
const MID: i32 = (27 + 129) / 2;
const BEND: f32 = 8.;
const A: f32 = SIDE as f32 - BEND;
const B: f32 = (129 - MID) as f32 - BEND;

struct Loop {
    centre: V3,
    across: V3,
    along: V3,
    radius: f32,
    road: bool,
}

impl Loop {
    fn new(town: &Ford, lane: usize) -> Self {
        let [x, z] = town.world([0, MID]);
        let axis = |p| {
            let [a, b] = town.world(p);
            [(a - x) as f32, 0., (b - z) as f32]
        };
        Self {
            centre: [x as f32 + 0.5, town.pos[1] as f32 + 14., z as f32 + 0.5],
            across: axis([1, MID]),
            along: axis([0, MID + 1]),
            road: false,
            radius: BEND + if lane == 0 { -2. } else { 2. },
        }
    }

    // Straight spans meet eight chords per quarter turn at the tangent.
    fn segments(&self, mut visit: impl FnMut(Option<(f32, f32)>, (V3, V3))) {
        let curve = self.radius * TAU / 4.;
        let length = 4. * (A + B + curve);
        let mut at = 0.;
        for straight in [2. * A, 2. * B, 2. * A, 2. * B] {
            visit(
                Some((at / length, straight / length)),
                self.at((at + straight) / length),
            );
            at += straight;
            for i in 1..=8 {
                visit(None, self.at((at + curve * i as f32 / 8.) / length));
            }
            at += curve;
        }
    }

    // Sample by distance so the vehicles neither brake nor snap at the
    // junction of a straight with a quarter circle. The second half of
    // the circuit is the first half turned through 180 degrees.
    fn at(&self, phase: f32) -> (V3, V3) {
        let r = self.radius;
        let bend = r * TAU / 4.;
        let half = 2. * (A + B + bend);
        let t = phase - crate::math::floor(phase) as f32;
        let (sign, start) = if t < 0.5 { (1., 0.) } else { (-1., 0.5) };
        let d = (t - start) * 2. * half;
        let (x, z, dx, dz) = if d < 2. * A {
            (d - A, -B - r, 1., 0.)
        } else if d < 2. * A + bend {
            let (s, c) = sin_cos((d - 2. * A) / r);
            (A + r * s, -B - r * c, c, s)
        } else if d < half - bend {
            (A + r, d - 2. * A - bend - B, 0., 1.)
        } else {
            let (s, c) = sin_cos((d - half + bend) / r);
            (A + r * c, B + r * s, -s, c)
        };
        let orient = |u, v| add(scale(self.across, u * sign), scale(self.along, v * sign));
        (add(self.centre, orient(x, z)), orient(dx, dz))
    }
}

fn paint(out: &mut Vec<f32>, p: [V3; 4], id: block::Id, light: f32, n: V3) {
    let (a, b, c, d) = textures::block_uv(id);
    quad(out, p, [(-a, b), (-c, b), (-c, d), (-a, d)], light, n)
}

// A tapered shell swept along the direction of travel. Ring sections are
// (distance along the cabin, half-width, half-height, centre height).
fn pod(out: &mut Vec<f32>, pos: V3, turn: Turn, colour: block::Id, close: bool) {
    // Short two-seat runabout, swept courier, tall shuttle and low coupe.
    let sides = if close { 9 } else { 5 };
    let (width, height, length, visor, tail) = match colour {
        block::LIMESTONE => (0.67, 0.78, 0.54, 0.25, 0.62),
        block::CLAY => (0.58, 0.53, 0.83, 0.64, 0.12),
        block::CONCRETE => (0.74, 0.97, 0.74, 0.08, 0.92),
        _ => (0.78, 0.50, 0.67, -0.38, 0.24),
    };
    let point = |x, y, z| add(pos, turn.apply([x * width, y * height, z * length]));

    let mut shell = |rings: &[[f32; 4]], dx: f32, id: block::Id, light: f32| {
        let at = |[z, w, h, y]: [f32; 4], i| {
            let (s, c) = sin_cos(i as f32 * TAU / sides as f32);
            point(dx + w * c, y + h * s, z)
        };
        for i in 0..sides {
            for pair in rings.windows(2) {
                let [a, b, c, d] = [
                    at(pair[0], i),
                    at(pair[0], i + 1),
                    at(pair[1], i + 1),
                    at(pair[1], i),
                ];
                let n = normalize(cross(sub(c, a), sub(d, b)));
                paint(out, [a, b, c, d], id, light, n);
            }
            for (end, sign) in [(rings[0], -1.), (*rings.last().unwrap(), 1.)] {
                let p = point(dx, end[3], end[0]);
                let (u, v, _, _) = textures::block_uv(id);
                let mut tri = [p, at(end, i), at(end, i + 1)];
                if sign < 0. {
                    tri.swap(1, 2);
                }
                for q in tri {
                    super::push_vertex(out, q, (-u, v), light, scale(turn.0[2], sign), 0.);
                }
            }
        }
    };
    shell(
        &[
            [-2.25, 0.42, 0.12, 0.],
            [-1.3, 1., 0.4, 0.],
            [0.65, 1.08, 0.45, 0.],
            [2., tail, 0.21, 0.18],
        ],
        0.,
        colour,
        1.,
    );
    shell(
        &[
            [-1.65, 0.36, 0.1, 0.18],
            [-0.52 + visor, 0.85, 0.5, 0.4],
            [0.56 + visor, 0.84, 0.48, 0.4],
            [1.26, 0.46, 0.1, 0.3],
        ],
        0.,
        block::GREEN_GLASS,
        0.96,
    );
    if close {
        for dx in [-1., 1.] {
            shell(
                &[
                    [-1.25, 0.08, 0.08, -0.22],
                    [0.4, 0.27, 0.24, -0.19],
                    [1.7, 0.18, 0.17, -0.04],
                ],
                dx,
                block::CONCRETE,
                1.,
            );
            shell(
                &[[1.7, 0.15, 0.14, -0.04], [1.84, 0.11, 0.1, -0.04]],
                dx,
                block::AMBER_GLASS,
                3.8,
            );
        }
    }
    shell(
        &[[-2.3, 0.32, 0.055, 0.], [-2.25, 0.35, 0.055, 0.]],
        0.,
        block::LIMESTONE,
        4.,
    );
}

// A narrow luminous cable with a triangular cross section. Consecutive
// segments share their end rings, including the transitions into each turn.
fn ribbon(out: &mut Vec<f32>, path: &Loop) {
    let up = [0., 1., 0.];
    let ring = |(p, f)| {
        let c = sub(p, up);
        let side = scale(cross(f, up), 0.047);
        [sub(c, side), add(c, side), add(c, scale(up, 0.073))]
    };
    let mut prev = ring(path.at(0.));
    path.segments(|_, next| {
        let end = ring(next);
        for i in 0..3 {
            let j = (i + 1) % 3;
            let points = [prev[i], prev[j], end[j], end[i]];
            let n = if i == 0 {
                scale(up, -1.)
            } else {
                normalize(add(
                    scale(cross(next.1, up), if i == 1 { 1. } else { -1. }),
                    scale(up, 0.64),
                ))
            };
            paint(out, points, block::LIMESTONE, 2.85, n);
        }
        prev = end;
    });
    for v in out.chunks_exact_mut(FLOATS_PER_VERTEX) {
        v[9] = -0.4;
    }
}

/// Per-renderer caches, populated only in sight of the town.
#[derive(Default)]
pub struct Traffic {
    bodies: [[Vec<f32>; 2]; 4],
    guides: [Vec<f32>; 2],
    track: Vec<f32>,
    origin: Option<(V3, V3)>,
}

// Suspend a lane through a player's new building. Scanning the modification
// index by column also covers changes outside the currently loaded chunks.
fn blocked(world: &World, path: &Loop) -> bool {
    let [x, y, z] = path.centre.map(crate::math::floor);
    // Distance from the inner rectangle measures clearance along both
    // straight sections and bends. Include the cell corners and the swing
    // of the engines on the tighter turn.
    let (a, b) = if path.across[0] == 0. { (B, A) } else { (A, B) };
    let (bottom, top) = if path.road {
        (y - 1, y + 3)
    } else {
        (y - 2, y + 1)
    };
    let low = path.radius - 2.5;
    let high = path.radius + 2.5;
    if world.modifications.is_empty() {
        return false;
    }
    let extent = (a + high) as i32;
    (x - extent..=x + extent).any(|i| {
        world
            .modifications
            .range((i, bottom, i32::MIN)..=(i, top, i32::MAX))
            .any(|(&(_, h, k), &id)| {
                // The rail bed needs support even after a road edit.
                let clear = if path.road && h == bottom {
                    block::is_solid(id)
                } else {
                    id == block::AIR
                };
                if clear {
                    return false;
                }
                let dx = ((i - x).abs() as f32 - a).max(0.);
                let dz = ((k - z).abs() as f32 - b).max(0.);
                let d = dx * dx + dz * dz;
                (low * low..=high * high).contains(&d)
            })
    })
}

impl Traffic {
    pub fn draw(
        &mut self,
        out: &mut Vec<f32>,
        world: &World,
        town: &Ford,
        eye: V3,
        now: u32,
        mut mark: impl FnMut(Option<u8>, usize),
        misses: impl Fn(V3) -> bool,
    ) {
        let era = town.era();
        if town.age == 0. {
            return;
        }
        let first = Loop::new(town, 0);
        let delta = sub(first.centre, eye);
        if dot(delta, delta) > 230. * 230. {
            return;
        }
        let key = Some((first.centre, first.across));
        if self.origin != key {
            self.origin = key;
            self.track.clear();
            for g in &mut self.guides {
                g.clear();
            }
        }
        for lane in 0..2 {
            let mut path = Loop::new(town, lane);
            if era != 5 {
                path.road = true;
                path.centre[1] = town.pos[1] as f32 + 1.;
                path.radius = BEND + if lane == 0 { -1.23 } else { 1.23 };
            }
            if blocked(world, &path) {
                continue;
            }
            let direction = if lane == 0 { 1. } else { -1. };
            if era != 5 {
                let tram = lane == 0 && era >= 3;
                if tram {
                    if self.track.is_empty() {
                        rails::build(&mut self.track, &path);
                    }
                    mark(None, out.len());
                    out.extend_from_slice(&self.track);
                }
                let period = if era <= 2 {
                    134000
                } else if tram {
                    62000
                } else {
                    46000
                };
                let count = if era <= 2 {
                    4
                } else if tram {
                    3
                } else {
                    8
                };
                for i in 0..count {
                    let phase = direction * (now % period) as f32 / period as f32
                        + i as f32 / count as f32
                        + lane as f32 / 8.;
                    let (p, forward) = path.at(phase);
                    let d = sub(p, eye);
                    if misses(p) || dot(d, d) > 145. * 145. {
                        continue;
                    }
                    mark(Some((lane * 8 + i) as u8), out.len());
                    vehicles::vehicle(
                        out,
                        p,
                        Turn::facing(scale(forward, -direction)),
                        era,
                        tram,
                        // Ground travel in blocks. Keep wheel phase precise after many hours.
                        ((now as f64 * (4.0 * (A + B) + TAU * path.radius) as f64 / period as f64)
                            % (0.52 * core::f64::consts::TAU * 64.0))
                            as f32,
                        dot(d, d) < 52. * 52.,
                    );
                }
                continue;
            }
            let strip = &mut self.guides[lane];
            if strip.is_empty() {
                ribbon(strip, &path);
            }
            mark(None, out.len());
            out.extend_from_slice(strip);
            let period = if lane == 0 { 32000 } else { 40000 };
            for i in 0..8 {
                let phase = direction * (now % period) as f32 / period as f32
                    + (i / 2) as f32 / 4.
                    + (i % 2) as f32 * 0.037
                    + lane as f32 / 8.;
                let (p, forward) = path.at(phase);
                let d = sub(p, eye);
                let turn = Turn::facing(scale(forward, direction));
                let paint = [
                    block::LIMESTONE,
                    block::CLAY,
                    block::CONCRETE,
                    block::SANDSTONE,
                ][i % 4];
                if misses(p) {
                    continue;
                }
                mark(Some((lane * 8 + i) as u8), out.len());
                let near = dot(d, d) < 34. * 34.;
                let model = &mut self.bodies[i % 4][near as usize];
                if model.is_empty() {
                    pod(model, [0.; 3], Turn::NONE, paint, near);
                }
                for v in model.chunks_exact(FLOATS_PER_VERTEX) {
                    let q = add(p, turn.apply([v[0], v[1], v[2]]));
                    let n = turn.apply([v[6], v[7], v[8]]);
                    super::push_vertex(out, q, (v[3], v[4]), v[5], n, v[9]);
                }
            }
        }
    }
}
#[test]
fn traffic_changes_with_the_era_and_clears_the_bell() {
    let mut scene = crate::world::World::with_land(44, 9);
    scene.found_cities(&Vec::new());
    let mut town = scene.lines.ford.as_deref().unwrap().clone();
    let eye = Loop::new(&town, 0).centre;
    let mut mesh = Vec::new();
    let mut traffic = Traffic::default();
    let mut draw = |out: &mut Vec<f32>, town: &Ford, eye, now| {
        traffic.draw(out, &scene, town, eye, now, |_, _| {}, |_| false)
    };
    town.age = 0.;
    draw(&mut mesh, &town, eye, 0);
    assert!(mesh.is_empty());
    for age in [1.5, 2.5, 3.5, 4.5] {
        town.grow(age);
        mesh.clear();
        draw(&mut mesh, &town, eye, 0);

        assert!(!mesh.is_empty());
        for v in mesh.chunks_exact(FLOATS_PER_VERTEX) {
            assert!(v.iter().all(|n| n.is_finite()));
            assert!((0.85..5.5).contains(&(v[1] - town.pos[1] as f32)));
        }
        let mut next = Vec::new();
        draw(&mut next, &town, eye, 1000);
        assert!(mesh != next);
    }
    mesh.clear();
    let [rx, rz] = town.world([0, 27]);
    let mut obstruction = World::with_land(44, 9);
    obstruction
        .modifications
        .insert((rx, town.pos[1] + 3, rz), block::STONE);
    Traffic::default().draw(&mut mesh, &obstruction, &town, eye, 0, |_, _| {}, |_| false);
    assert!(mesh.is_empty());
    obstruction.modifications.clear();
    obstruction
        .modifications
        .insert((rx, town.pos[1], rz), block::AIR);
    Traffic::default().draw(&mut mesh, &obstruction, &town, eye, 0, |_, _| {}, |_| false);
    assert!(mesh.is_empty(), "no floating tracks over a missing road");
    town.grow(9.);
    draw(&mut mesh, &town, add(eye, [500., 0., 0.]), 0);
    assert!(mesh.is_empty());
    use crate::land::ford::{Role, PLOTS};
    let bell = PLOTS.iter().find(|p| p.role == Role::Belfry).unwrap();
    let [x, z] = town.world(bell.at);
    for t in (0..40000).step_by(250) {
        mesh.clear();
        draw(&mut mesh, &town, eye, t);
        assert!(!mesh.is_empty() && mesh.len() <= 4096 * 3 * super::FLOATS_PER_VERTEX);
        for p in mesh.chunks_exact(super::FLOATS_PER_VERTEX) {
            assert!(p.iter().all(|n| n.is_finite()));
            assert!(p[1] > town.pos[1] as f32 + 12.);
            assert!((p[0] - x as f32 - 0.5).abs() > 4.5 || (p[2] - z as f32 - 0.5).abs() > 4.5);
        }
    }
    let path = Loop::new(&town, 0);
    assert_ne!(path.at(0.).0, path.at(0.5).0);
    let delta = sub(path.at(0.).0, path.at(1.).0);
    assert!(dot(delta, delta) < 0.001);
    let [x, y, z] = path.at(0.).0.map(crate::math::floor);
    let mut cars = |world: &World, now| {
        mesh.clear();
        let mut spans = Vec::new();
        traffic.draw(
            &mut mesh,
            world,
            &town,
            eye,
            now,
            |id, at| spans.push((id, at)),
            |_| false,
        );
        spans.push((None, mesh.len()));
        spans
            .windows(2)
            .filter_map(|pair| {
                let (id, at) = pair[0];
                let id = id?;
                assert!(pair[1].1 >= at + 3 * FLOATS_PER_VERTEX);
                Some((id, [mesh[at], mesh[at + 2]]))
            })
            .collect::<Vec<_>>()
    };
    let start = cars(&scene, 0);
    assert_eq!(start.len(), 16);
    assert!(start
        .iter()
        .zip(cars(&scene, 1000))
        .all(|(a, b)| a.0 == b.0 && a.1 != b.1));
    scene.modifications.insert((x, y, z), block::STONE);
    assert_eq!(cars(&scene, 0), start[8..]);
    assert!(blocked(&scene, &path));
    assert!(!blocked(&scene, &Loop::new(&town, 1)));
    scene.modifications.insert((x, y, z), block::AIR);
    assert!(!blocked(&scene, &path));
    assert_eq!(cars(&scene, 0), start);
    scene.modifications.insert((x, y - 2, z), block::STONE);
    assert!(blocked(&scene, &path));
}

#[test]
fn lanes_track_all_four_streets_and_clear_the_square() {
    let mut scene = World::with_land(164, 9);
    scene.found_cities(&Vec::new());
    let town = scene.lines.ford.as_deref().unwrap().clone();
    let [x, z] = town.world([0, MID]);
    for lane in 0..2 {
        let path = Loop::new(&town, lane);
        let mut streets = [false; 4];
        let mut last = path.at(-1. / 512.);
        for i in 0..512 {
            let (p, f) = path.at(i as f32 / 512.);
            let rel = sub(p, path.centre);
            let u = dot(rel, path.across);
            let v = dot(rel, path.along) + MID as f32;
            assert_eq!(p[1], town.pos[1] as f32 + 14.);
            assert!(
                (u.abs() - SIDE as f32).abs() <= 4.
                    || (v - 27.).abs() <= 4.
                    || (v - 129.).abs() <= 4.
            );
            if u.abs() < 1. {
                streets[usize::from(v > MID as f32)] = true;
            }
            if (v - MID as f32).abs() < 1. {
                streets[2 + usize::from(u > 0.)] = true;
            }
            let step = sub(p, last.0);
            assert!((0.56..0.78).contains(&dot(step, step)) && dot(f, last.1) > 0.98);
            let cell = p.map(crate::math::floor);
            let at = (cell[0], cell[1], cell[2]);
            scene.modifications.insert(at, block::STONE);
            assert!(blocked(&scene, &path));
            scene.modifications.remove(&at);
            last = (p, f);
        }
        assert!(streets.into_iter().all(|s| s));
        scene
            .modifications
            .insert((x, town.pos[1] + 14, z), block::STONE);
        assert!(!blocked(&scene, &path));
    }
}

#[test]
fn the_two_light_strips_close_and_the_four_cabins_have_different_profiles() {
    let mut scene = World::with_land(44, 9);
    scene.found_cities(&Vec::new());
    let town = scene.lines.ford.as_ref().unwrap();
    for lane in 0..2 {
        let path = Loop::new(town, lane);
        let mut strip = Vec::new();
        ribbon(&mut strip, &path);
        let face = 6 * FLOATS_PER_VERTEX;
        let ring = face * 3;
        assert_eq!(strip.len(), 36 * ring);
        let spans = strip.chunks_exact(ring).collect::<Vec<_>>();
        for (i, s) in spans.iter().enumerate() {
            let neighbor = spans[(i + 1) % spans.len()];
            let shared = s
                .chunks_exact(FLOATS_PER_VERTEX)
                .filter(|v| {
                    neighbor.chunks_exact(FLOATS_PER_VERTEX).any(|p| {
                        let d = sub([p[0], p[1], p[2]], [v[0], v[1], v[2]]);
                        dot(d, d) < 0.00001
                    })
                })
                .count();
            assert_eq!(shared, 9);
        }
    }
    let mut lengths = Vec::new();
    for colour in [
        block::LIMESTONE,
        block::CLAY,
        block::CONCRETE,
        block::SANDSTONE,
    ] {
        let mut mesh = Vec::new();
        pod(&mut mesh, [0.; 3], Turn::NONE, colour, true);
        let (mut front, mut back) = (0f32, 0f32);
        for p in mesh.chunks_exact(FLOATS_PER_VERTEX) {
            front = front.min(p[2]);
            back = back.max(p[2]);
        }
        let length = back - front;
        assert!(length < 3.6 && !lengths.contains(&length));
        lengths.push(length);
    }
}
