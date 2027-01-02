//! Two elevated one-way lanes above the future market. This is local scenery,
//! like swifts over a roof. It never writes vehicles into the saved world.
use super::{block, castle::quad, textures, Vec, World, FLOATS_PER_VERTEX};
use crate::{
    land::ford::Ford,
    math::{add, cross, dot, normalize, scale, sin_cos, sub, Turn, V3},
};
use core::f32::consts::TAU;

struct Loop {
    centre: V3,
    across: V3,
    along: V3,
}

impl Loop {
    fn new(town: &Ford, lane: usize) -> Self {
        let [x, z] = town.world([0, 66]);
        let axis = |p, size| {
            let [a, b] = town.world(p);
            scale([(a - x) as f32, 0., (b - z) as f32], size)
        };
        let outer = lane as f32;
        Self {
            centre: [
                x as f32 + 0.5,
                town.pos[1] as f32 + 19. + outer * 4.,
                z as f32 + 0.5,
            ],
            across: axis([1, 66], 58. + outer * 8.),
            along: axis([0, 67], 37. + outer * 6.),
        }
    }

    fn at(&self, angle: f32) -> (V3, V3) {
        let (s, c) = sin_cos(angle);
        let point = add(
            self.centre,
            add(scale(self.across, c), scale(self.along, s)),
        );
        (
            point,
            normalize(sub(scale(self.along, c), scale(self.across, s))),
        )
    }
}

fn paint(out: &mut Vec<f32>, p: [V3; 4], id: block::Id, light: f32, n: V3) {
    let (a, b, c, d) = textures::block_uv(id);
    quad(out, p, [(-a, b), (-c, b), (-c, d), (-a, d)], light, n)
}

// A tapered shell swept along the direction of travel. Ring sections are
// (distance along the cabin, half-width, half-height, centre height).
fn pod(out: &mut Vec<f32>, pos: V3, turn: Turn, colour: block::Id, close: bool) {
    let sides = if close { 12 } else { 6 };
    let mut shell = |rings: &[[f32; 4]], dx: f32, id: block::Id, light: f32| {
        let at = |[z, w, h, y]: [f32; 4], i| {
            let (s, c) = sin_cos(i as f32 * TAU / sides as f32);
            add(pos, turn.apply([dx + w * c, y + h * s, z]))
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
                let p = add(pos, turn.apply([dx, end[3], end[0]]));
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
            [2., 0.62, 0.21, 0.18],
        ],
        0.,
        colour,
        1.,
    );
    shell(
        &[
            [-1.65, 0.36, 0.1, 0.18],
            [-0.52, 0.85, 0.5, 0.4],
            [0.56, 0.84, 0.48, 0.4],
            [1.26, 0.46, 0.1, 0.3],
        ],
        0.,
        block::GREEN_GLASS,
        0.96,
    );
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
    shell(
        &[[-2.3, 0.32, 0.055, 0.], [-2.25, 0.35, 0.055, 0.]],
        0.,
        block::LIMESTONE,
        4.,
    );
}

/// Per-renderer caches, populated lazily only at the future ford.
#[derive(Default)]
pub struct Traffic {
    bodies: [[Vec<f32>; 2]; 4],
    guides: [Vec<f32>; 2],
    origin: Option<(V3, V3)>,
}

// Suspend a lane through a player's new building. Scanning the modification
// index by column also covers changes outside the currently loaded chunks.
fn blocked(world: &World, path: &Loop) -> bool {
    let [x, y, z] = path.centre.map(crate::math::floor);
    let r = crate::math::length(path.across);
    let s = crate::math::length(path.along);
    let (a, b) = if path.across[0] == 0. { (s, r) } else { (r, s) };
    if world.modifications.is_empty() {
        return false;
    }
    let extent = a as i32 + 3;
    (x - extent..=x + extent).any(|i| {
        world
            .modifications
            .range((i, y - 2, i32::MIN)..=(i, y + 1, i32::MAX))
            .any(|(&(_, _, k), &id)| {
                if id == block::AIR {
                    return false;
                }
                let dx = (i - x) as f32 / a;
                let dz = (k - z) as f32 / b;
                let d = dx * dx + dz * dz;
                (0.8..=1.22).contains(&d)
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
        if town.era() != 5 {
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
            for g in &mut self.guides {
                g.clear();
            }
        }
        for lane in 0..2 {
            let path = Loop::new(town, lane);
            if blocked(world, &path) {
                continue;
            }
            let direction = if lane == 0 { 1. } else { -1. };
            let guide = if lane == 0 {
                block::GREEN_GLASS
            } else {
                block::AMBER_GLASS
            };
            let strip = &mut self.guides[lane];
            if strip.is_empty() {
                for i in 0..64 {
                    let (p, f) = path.at(TAU * i as f32 / 64.);
                    let up = [0., 1., 0.];
                    let across = scale(cross(f, up), 0.16);
                    let centre = sub(p, up);
                    let (a, b) = (sub(centre, f), add(centre, f));
                    let points = [
                        sub(a, across),
                        add(a, across),
                        add(b, across),
                        sub(b, across),
                    ];
                    for sign in [-1., 1.] {
                        paint(strip, points, guide, 2.4, scale(up, sign));
                        let h = scale(up, 0.07);
                        paint(
                            strip,
                            [sub(a, h), add(a, h), add(b, h), sub(b, h)],
                            guide,
                            2.4,
                            normalize(scale(across, sign)),
                        );
                    }
                }
            }
            mark(None, out.len());
            out.extend_from_slice(strip);
            let period = if lane == 0 { 32000 } else { 40000 };
            for i in 0..4 {
                let angle = TAU
                    * (direction * (now % period) as f32 / period as f32
                        + i as f32 / 4.
                        + lane as f32 / 8.);
                let (p, forward) = path.at(angle);
                let d = sub(p, eye);
                let turn = Turn::facing(scale(forward, direction));
                let paint = [
                    block::LIMESTONE,
                    block::CLAY,
                    block::CONCRETE,
                    block::SANDSTONE,
                ][i];
                if misses(p) {
                    continue;
                }
                mark(Some((lane * 4 + i) as u8), out.len());
                let near = dot(d, d) < 48. * 48.;
                let model = &mut self.bodies[i][near as usize];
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
fn lights_and_cars_arrive_only_in_the_future_and_clear_the_bell() {
    let mut scene = crate::world::World::with_land(44, 9);
    let mut town = crate::land::ford::find(&scene.lines, None, None).unwrap();
    let eye = Loop::new(&town, 0).centre;
    let mut mesh = Vec::new();
    let mut traffic = Traffic::default();
    let mut draw = |out: &mut Vec<f32>, town: &Ford, eye, now| {
        traffic.draw(out, &scene, town, eye, now, |_, _| {}, |_| false)
    };
    town.grow(4.9);
    draw(&mut mesh, &town, eye, 0);
    assert!(mesh.is_empty());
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
            assert!(p[1] > town.pos[1] as f32 + 17.);
            assert!((p[0] - x as f32 - 0.5).abs() > 4.5 || (p[2] - z as f32 - 0.5).abs() > 4.5);
        }
    }
    let path = Loop::new(&town, 0);
    assert_ne!(path.at(0.).0, path.at(1.).0);
    let delta = sub(path.at(0.).0, path.at(TAU).0);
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
    assert_eq!(start.len(), 8);
    assert!(start
        .iter()
        .zip(cars(&scene, 1000))
        .all(|(a, b)| a.0 == b.0 && a.1 != b.1));
    scene.modifications.insert((x, y, z), block::STONE);
    assert_eq!(cars(&scene, 0), start[4..]);
    assert!(blocked(&scene, &path));
    assert!(!blocked(&scene, &Loop::new(&town, 1)));
    scene.modifications.insert((x, y, z), block::AIR);
    assert!(!blocked(&scene, &path));
    assert_eq!(cars(&scene, 0), start);
    scene.modifications.insert((x, y - 2, z), block::STONE);
    assert!(blocked(&scene, &path));
}
