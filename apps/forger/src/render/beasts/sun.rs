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
        let dy = self.sample(x, z);
        if dy.abs() <= 0.65 { return dy; }
        // Test the rise along the body rather than unrelated edges of
        // the tile. The tail can be over 0.65 m uphill on a 40° grade.
        let half = self.sample(0.5 * x, 0.5 * z);
        let limit = 0.09 + 0.425 * length([x, 0., z]);
        if half.abs() <= limit && (dy - half).abs() <= limit { dy } else { 0.0 }
    }

    fn sample(&mut self, x: f32, z: f32) -> f32 {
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
        (tile.at(p[0] - a as f32, p[2] - b as f32) - on.pos[1]) / on.size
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
        let n = if close { 56 } else { 22 };
        let mut body: [Ring; 57] = [([0.; 3], 0., 0.); 57];
        // The first quarter draws back as the neck rises. Keep the rest
        // pressed into the sand, sampling the actual floor along each S.
        for (i, ring) in body[..=n].iter_mut().enumerate() {
            let t = i as f32 / n as f32;
            let neck = ease(1.0 - t / 0.26);
            let z = -0.69 + 1.49 * t + 0.126 * alarm * neck;
            let bend = wave(14.6 * t - a.phase * 2.3 + 0.1 * wave(time * 0.9));
            let x = bend * (0.13 - 0.014 * march) * ease(t * 4.0)
                + neck * scan * 0.031;
            let width = (0.019 + 0.012 * ease(t * 4.0)) * (1.0 - 0.77 * ease((t - 0.60) / 0.40));
            let high = width * 0.91 * a.breath;
            let y = ground.at(x, z) + high * 0.83 + neck * (0.011 + 0.277 * alarm + 0.003 * scan);
            *ring = ([x, y, z], width, high);
        }
        self.tube(on, &body[..=n], FUR, 0.0);
        if close {
            let fine = Stand { sides: 6, ..*on };
            // Saddle diamonds follow the spine. Their centres sit inside
            // the skin so the pattern reads as scales even at a tight turn.
            for i in (2..n - 4).step_by(2) {
                let (p, width, high) = body[i];
                let axis = normalize(sub(body[i + 1].0, body[i - 1].0));
                let right = normalize(cross([0., 1., 0.], axis));
                let up = cross(axis, right);
                let centre = add(p, scale(up, high * 0.84));
                let end = scale(axis, 0.84 * width);
                self.tube(&fine, &[
                    (sub(centre, end), 0.002, 0.004),
                    (centre, width * 0.75, high * 0.24),
                    (add(centre, end), 0.002, 0.004),
                ], HAIR, 0.0);
                if on.sides >= 12 {
                    for sign in [-1., 1.] {
                        let spot = add(p, add(scale(right, sign * width * 0.80), scale(up, high * 0.50)));
                        self.bead(&fine, spot, [0.005, 0.005, 0.008], block::SANDSTONE);
                    }
                }
            }
            // Interlocking horn segments taper to a blunt button.
            let end = body[n].0;
            let axis = normalize(sub(end, body[n - 1].0));
            for i in 0..5 {
                let mut at = add(end, scale(axis, 0.008 + i as f32 * 0.012));
                let r = 0.013 - i as f32 * 0.0014;
                at[1] = ground.at(at[0], at[2]) + r;
                self.bead(&fine, at, [r, r, 0.009], block::SANDSTONE);
            }
        }
        let head = body[0].0;
        let pitch = (ground.at(head[0], head[2] - 0.13) - ground.at(head[0], head[2])).clamp(-0.09, 0.09);
        let at = |x, y, z| add(head, [x, y - z * pitch * (1.0 - alarm) / 0.13, z]);
        self.tube(on, &[
            (at(0., 0., 0.022), 0.018, 0.018),
            (at(0., 0.005, -0.008), 0.058, 0.024),
            (at(0., 0.005, -0.030), 0.052, 0.028),
            (at(0., 0.004, -0.096), 0.027, 0.018),
            (at(0., 0., -0.116), 0.016, 0.012),
        ], FUR, 0.0);
        if !close { return; }
        self.tube(on, &[(at(0., -0.013, -0.015), 0.049, 0.012),
            (at(0., -0.012, -0.109), 0.018, 0.008)], block::SANDSTONE, 0.0);
        for side in [-1.0f32, 1.0] {
            self.tube(on, &[(at(side * 0.055, 0.004, -0.010), 0.003, 0.008),
                (at(side * 0.037, 0.013, -0.062), 0.003, 0.004)], HAIR, 0.0);
            self.bead(on, at(side * 0.034, 0.015, -0.066), [0.009, 0.009, 0.011], YELLOW);
            self.bead(on, at(side * 0.041, 0.016, -0.068), [0.004, 0.007, 0.003], DARK);
            self.bead(on, at(side * 0.018, 0.011, -0.101), [0.003; 3], DARK);
        }
        let taste = ease((wave(time * 3.2) - 0.72) * 4.0);
        if taste > 0.08 && !down {
            let tip = at(0., -0.010 + 0.008 * wave(time * 27.0), -0.113 - 0.054 * taste);
            self.tube(on, &[(at(0., -0.008, -0.102), 0.005, 0.003), (tip, 0.003, 0.002)], RED, 0.0);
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
                site[1] = ground.at(site[0], site[2]) - 0.008 + lift * 0.048;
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
        (Species::Snake, 0.29, 0.93, 0.48),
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

#[test]
fn the_belly_stays_on_the_sand_behind_the_lifted_neck() {
    let mut c = Creature::shown(2, Species::Snake, [0.; 3]);
    c.farm.genes.female = true;
    c.grounded = true;
    let mut m = Movers::default();
    for step in 0..12 {
        c.nature.rears = step >= 6;
        c.stride = step as f32 * 0.13;
        c.still = if c.nature.rears { 1.0 } else { 0.0 };
        m.vertices.clear();
        m.beast(&c, 200 * step);
        // Inspect the actual triangles in ten slices, excluding head and neck.
        let mut lowest = [1.0f32; 10];
        for v in m.vertices.chunks_exact(crate::mesh::FLOATS_PER_VERTEX) {
            if (-0.25..0.75).contains(&v[2]) {
                let i = (((v[2] + 0.25) * 10.) as usize).min(9);
                lowest[i] = lowest[i].min(v[1]);
            }
        }
        assert!(lowest.iter().all(|&y| (-0.011..0.003).contains(&y)), "{lowest:?}");
    }
}

#[test]
fn sand_contact_across_and_along_slopes() {
    // Preload the same nine tiles that Floor obtains from the
    // world. An exact grade avoids depending on a particular generated hill.
    let world = World::new(1);
    let on = Stand { pos: [0.5, 0., 0.5], turn: Turn::NONE, size: 1., hurt: false, sides: 12 };
    let pose = Life { travel: 0., phase: 0., step: 0., clock: 0., breath: 1., chew: 0., flick: 0.,
        large: 1., lies: false, belly: 1. };
    let mut m = Movers::default();
    for degrees in [10.0f32, 25., 40.] {
        let slope = degrees.to_radians().tan();
        for [gx, gz] in [[slope, 0.], [0., slope], [-slope, 0.], [0., -slope]] {
            let height = |x: f32, z: f32| (x - 0.5) * gx + (z - 0.5) * gz;
            let tiles = core::array::from_fn(|k| {
                let x = (k % 3) as f32 - 1.;
                let z = (k / 3) as f32 - 1.;
                Some(Slope { cell: 0, shared: [true, true, true, k != 7], corners: [
                    height(x, z), height(x + 1., z), height(x, z + 1.), height(x + 1., z + 1.)] })
            });
            let mut floor = Floor { world: Some(&world), on: &on, tiles, seen: [true; 9] };
            let saved = floor.tiles[7];
            floor.tiles[7] = Some(Slope { cell: 0, corners: [1.; 4], shared: [false; 4] });
            assert_eq!(floor.at(0., 0.8), 0.0);
            floor.tiles[7] = saved;
            m.vertices.clear();
            m.scorpion(&on, &pose, &mut floor, 1., false);
            let mut feet = [false; 8];
            for v in m.vertices.chunks_exact(10) {
                let gap = v[1] - height(v[0], v[2]);
                let toe = sub([v[0], v[1], v[2]], on.pos);
                if gap.abs() < 0.013 && toe[0].abs() > 0.13 {
                    let z = toe[2] * (1. + gz * gz).sqrt();
                    for i in 0..4 {
                        if (z - (-0.078 + 0.056 * i as f32) * 1.94).abs() < 0.02 {
                            feet[i + 4 * (toe[0] > 0.) as usize] = true;
                        }
                    }
                }
            }
            assert!(feet.iter().all(|&b| b), "{gx} {gz} {feet:?}");
            for alarm in [0., 1.] {
                m.vertices.clear();
                m.serpent(&on, &pose, &mut floor, alarm, false);
                let mut low = [1.0f32; 11];
                for v in m.vertices.chunks_exact(10) {
                    if (0.25..1.35).contains(&v[2]) {
                        let j = (((v[2] - 0.25) * 10.) as usize).min(10);
                        low[j] = low[j].min(v[1] - height(v[0], v[2]));
                    }
                }
                assert!(low.iter().all(|&y| (-0.024..0.004).contains(&y)), "{gx} {gz} {low:?}");
            }
        }
    }
}
