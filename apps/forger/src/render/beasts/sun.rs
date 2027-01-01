//! Original ring models drawn in metres for Forger. A travelling bend runs
//! from the snake's neck to its tail. The scorpion walks on two alternating
//! sets of four legs, with separate grasping arms and a five-jointed tail.

use super::{block, Creature, Life, Movers, Ring, Species, Stand, World, DARK, FUR, HAIR, RED, YELLOW};
use crate::math::*;
use crate::relief::Slope;

fn wave(t: f32) -> f32 {
    sin_cos(t).0
}

fn ease(t: f32) -> f32 {
    let k = t.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Cache only the tiles actually touched by a belly or a foot. A vertical
/// step, a cave below the surface and an airborne animal keep the body frame.
struct Floor<'a> {
    world: Option<&'a World>,
    on: &'a Stand,
    tiles: [Option<Slope>; 9],
    seen: [bool; 9],
}

impl Floor<'_> {
    fn at(&mut self, x: f32, z: f32) -> f32 {
        let Some(world) = self.world else { return 0.0 };
        let on = self.on;
        let p = add(on.pos, on.turn.apply([x * on.size, 0.0, z * on.size]));
        let [a, _, b] = cell(p);
        let (i, j) = (a - floor(on.pos[0]) + 1, b - floor(on.pos[2]) + 1);
        if !(0..3).contains(&i) || !(0..3).contains(&j) { return 0.0; }
        let k = (i + 3 * j) as usize;
        if !self.seen[k] {
            self.seen[k] = true;
            let h = world.natural(a, b);
            if h > 0 && (h as f32 + 1.0 - on.pos[1]).abs() < 1.8 {
                self.tiles[k] = Some(Slope::of(world, a, b).unwrap_or(Slope {
                    cell: h, corners: [(h + 1) as f32; 4], shared: [false; 4],
                }));
            }
        }
        let Some(tile) = self.tiles[k] else { return 0.0 };
        let dy = (tile.at(p[0] - a as f32, p[2] - b as f32) - on.pos[1]) / on.size;
        if dy.abs() <= 0.65 { dy } else { 0.0 }
    }
}

impl Movers {
    pub(super) fn bask(&mut self, c: &Creature, on: &Stand, a: &Life, world: Option<&World>) {
        let down = c.is_down();
        let mut ground = Floor {
            world: world.filter(|_| c.grounded && !down && on.sides >= 6),
            on, tiles: [None; 9], seen: [false; 9],
        };
        let alarm = if c.nature.rears && !down { 0.94 + 0.06 * wave(a.clock * 6.0) } else { 0.0 };
        if c.species == Species::Snake {
            self.serpent(on, a, &mut ground, alarm, down);
        } else {
            self.scorpion(on, a, &mut ground, alarm, down);
        }
    }

    fn serpent(&mut self, on: &Stand, a: &Life, ground: &mut Floor<'_>, alarm: f32, down: bool) {
        let close = on.sides >= 8;
        let march = a.step * (1.0 - 0.78 * alarm);
        let time = if down { 0.0 } else { a.clock };
        let scan = wave(time * 1.9) * (1.0 - march);
        let n = if close { 28 } else { 16 };
        let mut body: [Ring; 29] = [([0.; 3], 0., 0.); 29];
        // The neck draws back to pay out the length needed to rise.
        // Slow the bend at the head so the snout can keep its bearing.
        for (i, ring) in body[..=n].iter_mut().enumerate() {
            let t = i as f32 / n as f32;
            let neck = ease(1.0 - t / 0.46);
            let z = -0.44 + 1.07 * t + 0.16 * alarm * neck;
            let crawl = wave(10.0 * t - a.phase * 2.3);
            let bask = wave(8.1 * t + 0.23 * wave(time * 0.9));
            let x = (0.157 * bask + march * (0.115 * crawl - 0.157 * bask)) * (1.0 - 0.71 * neck)
                + neck * scan * 0.037;
            let width = (0.047 + 0.018 * ease(t * 4.0)) * (1.0 - 0.94 * ease((t - 0.55) / 0.48));
            let high = width * 0.77 * a.breath;
            let y = ground.at(x, z) + high + neck * (0.022 + 0.315 * alarm + 0.005 * scan);
            *ring = ([x, y, z], width, high);
        }
        self.tube(on, &body[..=n], FUR, 0.0);
        // Dark saddle scales stagger down the back, edged with pale flecks.
        if close {
            for i in 1..n - 2 {
                let (p, width, high) = body[i];
                let axis = normalize(sub(body[i + 1].0, body[i - 1].0));
                let up = normalize(cross(axis, [1., 0., 0.]));
                let right = cross(up, axis);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let centre = add(p, add(scale(up, high * 0.87), scale(right, width * side * 0.20)));
                let r = 0.46 * width;
                self.tube(on, &[
                    (sub(centre, scale(axis, 0.020)), r * 0.35, 0.004),
                    (centre, r, 0.011),
                    (add(centre, scale(axis, 0.020)), r * 0.27, 0.004),
                ], HAIR, 0.0);
                if on.sides >= 12 && i % 2 == 0 {
                    for sign in [-1., 1.] {
                        let spot = add(p, add(scale(right, sign * width * 0.81), scale(up, high * 0.51)));
                        self.bead(on, spot, [0.009, 0.008, 0.013], block::SANDSTONE);
                    }
                }
            }
        }
        let head = body[0].0;
        let pitch = (ground.at(head[0], head[2] - 0.13) - ground.at(head[0], head[2])).clamp(-0.09, 0.09);
        let at = |x, y, z| add(head, [x, y - z * pitch * (1.0 - alarm) / 0.13, z]);
        self.tube(on, &[
            (at(0., 0., 0.025), 0.041, 0.032),
            (at(0., 0.010, -0.032), 0.077, 0.047),
            (at(0., 0.009, -0.082), 0.059, 0.043),
            (at(0., 0., -0.125), 0.037, 0.028),
            (at(0., -0.004, -0.139), 0.020, 0.018),
        ], FUR, 0.0);
        if !close { return; }
        self.tube(on, &[(at(0., -0.019, -0.046), 0.064, 0.018),
            (at(0., -0.017, -0.119), 0.037, 0.012)], block::SANDSTONE, 0.0);
        for side in [-1.0f32, 1.0] {
            self.bead(on, at(side * 0.056, 0.025, -0.080), [0.012, 0.014, 0.014], YELLOW);
            self.bead(on, at(side * 0.066, 0.026, -0.084), [0.005, 0.010, 0.004], DARK);
            self.bead(on, at(side * 0.028, 0.014, -0.130), [0.004; 3], DARK);
        }
        let taste = ease((wave(time * 3.2) - 0.72) * 4.0);
        if taste > 0.08 && !down {
            let tip = at(0., -0.010 + 0.008 * wave(time * 27.0), -0.132 - 0.054 * taste);
            self.tube(on, &[(at(0., -0.008, -0.124), 0.005, 0.003), (tip, 0.003, 0.002)], RED, 0.0);
            for side in [-1.0f32, 1.0] {
                let fork = add(tip, scale([side * 0.012, 0.003, -0.026], taste));
                self.tube(on, &[(tip, 0.003, 0.002), (fork, 0.001, 0.001)], RED, 0.0);
            }
        }
    }

    fn scorpion(&mut self, on: &Stand, a: &Life, ground: &mut Floor<'_>, alarm: f32, down: bool) {
        let close = on.sides >= 8;
        // The small rigid shield tilts with the floor. Individual tarsi
        // still land on the local triangle rather than the average plane.
        let grade = |a: f32, b: f32| ((a - b) / 0.30).clamp(-0.85, 0.85);
        let gx = grade(ground.at(0.15, 0.), ground.at(-0.15, 0.));
        let gz = grade(ground.at(0., 0.15), ground.at(0., -0.15));
        let normal = normalize([-gx, 1., -gz]);
        let back = normalize([0., gz, 1.]);
        let plane = Turn([cross(normal, back), normal, back]);
        let tilt = Stand { turn: Turn(plane.0.map(|axis| on.turn.apply(axis))), ..*on };
        let on = &tilt;
        let walk = a.step * (1.0 - 0.6 * alarm);
        let y = 0.073 + 0.014 * walk + 0.017 * alarm + (a.breath - 1.0) * 0.16;
        // A broad shield, then a soft waist under overlapping armoured plates.
        self.tube(on, &[
            ([0., y, -0.123], 0.051, 0.032),
            ([0., y, -0.077], 0.083, 0.051),
            ([0., y, -0.012], 0.068, 0.043),
            ([0., y, 0.053], 0.082, 0.051),
            ([0., y, 0.126], 0.069, 0.042),
            ([0., y, 0.161], 0.036, 0.029),
        ], HAIR, 0.0);
        if close {
            for i in 0..6 {
                let t = i as f32 * 0.2;
                let z = -0.003 + t * 0.133;
                let w = 0.074 + 0.014 * wave(t * 3.14) - 0.006 * t;
                self.bead(on, [0., y + 0.023, z], [w, 0.031, 0.018], FUR);
            }
            for side in [-1.0f32, 1.0] {
                self.bead(on, [side * 0.016, y + 0.048, -0.082], [0.010; 3], DARK);
                self.bead(on, [side * 0.018, y + 0.055, -0.086], [0.003; 3], block::SNOW);
                self.bead(on, [side * 0.046, y + 0.019, -0.121], [0.006; 3], DARK);
            }
        }
        let fine = Stand { sides: on.sides.min(6), ..*on };
        for side in [-1.0f32, 1.0] {
            for i in 0..4 {
                let phase = a.phase * 6.0 + i as f32 * core::f32::consts::PI;
                let (swing, up) = sin_cos(phase);
                let lift = (side * up).max(0.0) * walk;
                let z = -0.078 + 0.056 * i as f32;
                let stride = side * swing * 0.038 * walk;
                let x = side * ([0.185, 0.226, 0.222, 0.183][i] - 0.020 * lift);
                let toe = z * 1.94 + stride;
                let mut site = plane.apply([x, 0., toe]);
                site[1] = ground.at(site[0], site[2]) + 0.004 + lift * 0.048;
                let foot = plane.0.map(|axis| dot(site, axis));
                let hip = [side * 0.055, y, z];
                let knee = [x * 0.62, y + 0.043 + 0.019 * lift + 0.48 * foot[1], z * 1.31 + stride * 0.38];
                let heel = add(foot, [-0.015 * side, 0.026, -0.15 * z]);
                if close {
                    self.tube(&fine, &[(hip, 0.018, 0.018), (knee, 0.013, 0.013)], FUR, 0.0);
                    self.tube(&fine, &[(knee, 0.014, 0.014), (heel, 0.009, 0.009), (foot, 0.004, 0.004)], HAIR, 0.0);
                } else {
                    self.tube(&fine, &[(hip, 0.016, 0.016), (knee, 0.012, 0.012), (foot, 0.005, 0.005)], FUR, 0.0);
                }
            }
            // Pedipalps spread and lift as the pointed fingers open.
            let spread = 0.020 * alarm;
            let height = y + 0.048 * alarm + 0.007 * a.flick;
            let wrist = [side * (0.117 + spread), height, -0.173];
            let palm = add(wrist, [side * 0.008, 0., -0.049]);
            self.tube(on, &[
                ([side * 0.046, y, -0.095], 0.020, 0.022),
                ([side * 0.132, y + 0.018, -0.126], 0.022, 0.024),
                (wrist, 0.020, 0.017), (palm, 0.046, 0.033),
                (add(palm, [0., -0.003, -0.021]), 0.031, 0.021),
            ], FUR, 0.0);
            for jaw in [-1., 1.] {
                let base = add(palm, [jaw * 0.024, 0., -0.008]);
                let bend = add(palm, [jaw * (0.033 + spread), 0.005, -0.053]);
                let tip = add(palm, [jaw * (0.008 + spread), 0.013, -0.091]);
                self.tube(&fine, &[(base, 0.019, 0.019), (bend, 0.010, 0.012), (tip, 0.002, 0.003)], HAIR, 0.0);
            }
        }

        // Turn each link around the one before it. Its length stays fixed
        // while the tail unwinds from the ground and curls over the back.
        let mut joint = [0., y, 0.145];
        let mut tail = [(joint, 0.030, 0.030); 6];
        let sway = if down { 0.0 } else { wave(a.clock * 2.4) * 0.085 };
        for i in 0..5 {
            let low = [0.10, 0.55, 1.30, 2.19, 3.16][i];
            let high = [0.83, 1.32, 1.88, 2.48, 3.03][i];
            let (lift, back) = sin_cos(low + (high - low) * alarm);
            let dir = normalize([sway * i as f32 * 0.25, lift, back]);
            let next = add(joint, scale(dir, 0.067));
            let r = 0.028 - i as f32 * 0.0019;
            if close {
                self.tube(on, &[(joint, r * 0.72, r * 0.72),
                    (add(joint, scale(dir, 0.031)), r, r), (next, r * 0.72, r * 0.72)], FUR, 0.0);
            }
            tail[i + 1] = (next, r, r);
            joint = next;
        }
        if !close {
            self.tube(on, &tail, FUR, 0.0);
        }
        let bulb = add(joint, [0., -0.011, -0.025]);
        if close { self.bead(on, bulb, [0.027, 0.026, 0.037], HAIR); }
        self.tube(&fine, &[
            (joint, 0.019, 0.019),
            (add(bulb, [0., -0.005, -0.022]), 0.017, 0.017),
            (add(bulb, [0., -0.026, -0.042]), 0.009, 0.009),
            (add(bulb, [0., -0.059, -0.049]), 0.001, 0.001),
        ], DARK, 0.0);
    }
}

#[test]
fn warning_raises_the_silhouette_and_distance_reduces_the_mesh() {
    for (species, half, reach, height) in [
        (Species::Snake, 0.29, 0.68, 0.48),
        (Species::Scorpion, 0.25, 0.34, 0.36),
    ] {
        let mut c = Creature::shown(2, species, [0.; 3]);
        c.farm.genes.female = true;
        c.still = 1.0;
        let mut m = Movers::default();
        let mut highest = [0.0f32; 2];
        for i in 0..2 {
            c.nature.rears = i == 1;
            for step in 0..8 {
                c.stride = step as f32 * 0.16;
                c.still = if step == 0 { 1.0 } else { 0.0 };
                m.vertices.clear();
                m.beast(&c, 310 + step * 210);
                assert!(m.vertices.iter().all(|v| v.is_finite()));
                for p in m.vertices.chunks_exact(crate::mesh::FLOATS_PER_VERTEX) {
                    assert!(p[0].abs() <= half && p[2].abs() <= reach && p[1] <= height, "{species:?} {p:?}");
                    highest[i] = highest[i].max(p[1]);
                }
            }
        }
        assert!(highest[1] > highest[0] + 0.04);
        let near = m.vertices.len();
        m.eye = [0., 0., 90.];
        m.vertices.clear();
        m.beast(&c, 400);
        assert!(!m.vertices.is_empty() && m.vertices.len() * 3 < near);
    }
}
