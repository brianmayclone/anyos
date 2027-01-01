//! Everything of fishing that is seen: fish that bend while they swim, a rod
//! that bends under its load, a line that hangs, a float on the waves, rings
//! and drops on the water.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::flesh::Stand;
use super::movers::Movers;
use crate::angling::fish::{Fish, Kind};
use crate::angling::{rod, surface, Angling, Line, State};
use crate::block;
use crate::math::*;
use crate::textures::{DARK, FUR, HAIR, METAL, STRAW, RED, SHIRT, WOOL};
use crate::world::World;

const KNOTS: usize = 15;
const DT: f32 = 0.016;
/// The green of a pike.
const GREEN: crate::block::Id = SHIRT + 1;

/// A ring that grows on the water.
struct Ring {
    at: V3,
    age: f32,
    strong: f32,
}

struct Drop {
    pos: V3,
    vel: V3,
    age: f32,
}

#[derive(Default)]
pub struct Tackle {
    /// Now and one step before, from the tip of the rod to the float.
    lines: BTreeMap<u32, [(V3, V3); KNOTS]>,
    /// What every line did a moment ago.
    states: BTreeMap<u32, u8>,
    rings: Vec<Ring>,
    drops: Vec<Drop>,
    then: u32,
    /// Counts steps, for rings that come again and again.
    count: u32,
    dice: u32,
}

/// How far a rod gives way, and to where.
fn load(l: &Line) -> f32 {
    match l.state {
        State::Fight | State::Beast => 0.35 + l.strain * 0.55,
        State::Bite(_) => 0.16,
        State::Waiting if l.reels => 0.1,
        _ => 0.02,
    }
}

/// Points along the rod in the view of who holds it: -z is ahead.
fn bow(pos: V3, ahead: V3, line: Option<&Line>) -> (Turn, [V3; 9]) {
    let turn = Turn::facing(ahead);
    let local = |v: V3| [dot(v, turn.0[0]), dot(v, turn.0[1]), dot(v, turn.0[2])];
    let [grip, tip] = rod(pos, ahead).map(|p| local(sub(p, pos)));
    let pull = line.map_or([0.0, -0.03, 0.0], |l| {
        let to = sub(local(sub(l.float, pos)), tip);
        scale(normalize(add(to, [0.0, -0.001, 0.0])), load(l))
    });
    let points = core::array::from_fn(|i| {
        let t = i as f32 / 8.0;
        add(add(grip, scale(sub(tip, grip), t)), scale(pull, t * t * (1.6 - 0.6 * t)))
    });
    (turn, points)
}

fn tip(pos: V3, ahead: V3, line: &Line) -> V3 {
    let (turn, points) = bow(pos, ahead, Some(line));
    add(pos, turn.apply(points[8]))
}

impl Tackle {
    pub fn step(&mut self, world: &World, angling: &Angling, rods: &[(u32, V3, V3)], now: u32) {
        let steps = (now.wrapping_sub(self.then) / 16).min(4);
        if steps > 0 {
            self.then = now;
        }
        self.count = self.count.wrapping_add(steps);
        self.lines.retain(|id, _| angling.line(*id).is_some());
        self.states.retain(|id, _| angling.line(*id).is_some());
        let mut random = Random(self.dice.wrapping_add(now | 1));
        for l in &angling.lines {
            let state = l.state.to_u8();
            let before = self.states.insert(l.person, state).unwrap_or(state);
            let top = surface(world, l.float).map(|y| [l.float[0], y, l.float[2]]);
            if let Some(top) = top {
                let regular = |every: u32| steps > 0 && self.count % every < steps;
                match l.state {
                    State::Waiting if before == 0 => self.splash(top, 1.0, 9, &mut random),
                    State::Waiting if regular(if l.reels { 14 } else { 95 }) => self.rings.push(Ring { at: top, age: 0.0, strong: 0.35 }),
                    State::Bite(_) if regular(22) => self.splash(top, 0.7, 3, &mut random),
                    State::Fight if before == 3 => self.splash(top, 1.6, 16, &mut random),
                    State::Fight if regular(if l.runs || l.reels { 26 } else { 48 }) => {
                        let near = l.float[1] > top[1] - 0.8;
                        self.splash(top, if near { 0.9 } else { 0.5 }, if near { 5 } else { 0 }, &mut random);
                    }
                    _ => {}
                }
            }
            let Some(&(_, pos, ahead)) = rods.iter().find(|r| r.0 == l.person) else { continue };
            let from = tip(pos, ahead, l);
            let knots = self.lines.entry(l.person).or_insert_with(|| [(from, from); KNOTS]);
            for _ in 0..steps {
                hang(world, knots, from, l);
            }
            knots[0].0 = from;
            knots[KNOTS - 1].0 = l.float;
        }
        // Now and then one rises to the surface by itself.
        for f in &angling.shoal.fish {
            if steps > 0 && !f.hooked && random.unit() < 0.0012 * steps as f32 {
                if let Some(y) = surface(world, f.pos).filter(|y| *y - f.pos[1] < 1.4) {
                    self.rings.push(Ring { at: [f.pos[0], y, f.pos[2]], age: 0.0, strong: 0.8 });
                }
            }
        }
        self.dice = random.next();
        let dt = steps as f32 * DT;
        self.rings.iter_mut().for_each(|r| r.age += dt);
        self.rings.retain(|r| r.age < 1.0 + r.strong);
        let excess = self.rings.len().saturating_sub(40);
        self.rings.drain(..excess);
        for d in &mut self.drops {
            d.age += dt;
            d.vel[1] -= 9.8 * dt;
            d.pos = add(d.pos, scale(d.vel, dt));
        }
        self.drops.retain(|d| {
            let [x, y, z] = cell(d.pos);
            d.age < 1.2 && (d.vel[1] > 0.0 || world.get_block(x, y, z) == block::AIR)
        });
    }

    fn splash(&mut self, at: V3, strong: f32, drops: usize, random: &mut Random) {
        self.rings.push(Ring { at, age: 0.0, strong });
        for _ in 0..drops.min(80usize.saturating_sub(self.drops.len())) {
            let mut vel = random.vector(0.9 * strong);
            vel[1] = (1.2 + random.unit() * 1.8) * strong.max(0.7);
            self.drops.push(Drop { pos: at, vel, age: 0.0 });
        }
    }
}

/// The line hangs by its weight. With a fish on it, it is straight.
fn hang(world: &World, knots: &mut [(V3, V3); KNOTS], from: V3, l: &Line) {
    let slack = match l.state {
        State::Fight | State::Beast if l.reels || l.runs => 0.98,
        State::Fight | State::Beast => 1.03,
        State::Bite(_) => 1.01,
        State::Waiting if l.reels => 1.004,
        _ => 1.012,
    };
    for (p, old) in knots.iter_mut() {
        let way = scale(sub(*p, *old), 0.96);
        *old = *p;
        *p = add(add(*p, way), [0.0, -9.8 * DT * DT * 0.6, 0.0]);
    }
    let link = length(sub(l.float, from)) * slack / (KNOTS - 1) as f32;
    for _ in 0..14 {
        knots[0].0 = from;
        knots[KNOTS - 1].0 = l.float;
        for i in 0..KNOTS - 1 {
            let gap = sub(knots[i + 1].0, knots[i].0);
            let far = length(gap);
            if far > link {
                let half = scale(gap, (far - link) * 0.5 / far);
                knots[i].0 = add(knots[i].0, half);
                knots[i + 1].0 = sub(knots[i + 1].0, half);
            }
        }
    }
    if matches!(l.state, State::Fight | State::Beast) {
        return;
    }
    // It floats on the water.
    for (p, old) in &mut knots[1..KNOTS - 1] {
        if let Some(y) = surface(world, *p).filter(|y| p[1] < *y) {
            p[1] = y + 0.01;
            old[1] = p[1];
        }
    }
}

impl Movers {
    /// A place in the world as the origin of round shapes.
    fn at(&self, pos: V3, sides: usize) -> Stand {
        Stand { pos, turn: Turn::NONE, size: 1.0, hurt: false, sides }
    }

    pub(super) fn fish(&mut self, f: &Fish) {
        let far = length(sub(f.pos, self.eye));
        // Nobody sees that far into the water.
        if far > 28.0 {
            return;
        }
        let back = scale(f.ahead, -1.0);
        // A pike can dart vertically at a fish directly overhead.
        let axis = if f.kind == Kind::Pike && back[0] * back[0] + back[2] * back[2] <= 1e-12 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
        let right = normalize(cross(axis, back));
        let on = Stand { pos: f.pos, turn: Turn([right, cross(back, right), back]), size: f.long(), hurt: false, sides: if far < 5.0 { 10 } else if far < 12.0 { 6 } else { 4 } };
        // The whole body is a wave that grows towards the tail.
        let sway = |z: f32| {
            let k = z + 0.5;
            sin_cos(f.beat - z * 5.0).0 * (0.012 + 0.1 * k * k)
        };
        if f.kind == Kind::Pike && far < 12.0 {
            self.pike(&on, f, far, sway);
            return;
        }
        let (thick, high) = match f.kind {
            Kind::Trout => (0.085, 0.13),
            Kind::Perch => (0.095, 0.18),
            Kind::Pike => (0.06, 0.085),
        };
        let ring = |z: f32, k: f32| ([sway(z), 0.0, z], thick * k, high * k);
        // A pike is long and keeps its thickness, with a flat snout.
        let shape = if f.kind == Kind::Pike { [0.35, 0.75, 1.0, 1.0, 0.95, 0.55, 0.3] } else { [0.3, 0.72, 1.0, 0.95, 0.72, 0.42, 0.22] };
        let places = [-0.5, -0.4, -0.2, 0.0, 0.16, 0.3, 0.38];
        let rings: [_; 7] = core::array::from_fn(|i| ring(places[i], shape[i]));
        self.tube(&on, &rings, if f.kind == Kind::Pike { GREEN } else { METAL }, 0.0);
        // Darker from above, as it is with fish.
        let above = rings.map(|(p, w, h)| (add(p, [0.0, h * 0.42, 0.0]), w * 0.82, h * 0.64));
        self.tube(&on, &above, if f.kind == Kind::Trout { HAIR } else { FUR }, 0.0);
        let fins = if f.kind == Kind::Perch { RED } else { HAIR };
        let tail = |z: f32, h: f32| ([sway(z), 0.0, z], 0.007, h);
        let on = Stand { sides: 4, ..on };
        self.tube(&on, &[tail(0.36, 0.03), tail(0.43, 0.075), tail(0.5, 0.13)], fins, 0.0);
        if far > 12.0 {
            return;
        }
        let top = if f.kind == Kind::Pike { 0.2 } else { -0.04 };
        let fin = |z: f32, y: f32, h: f32| ([sway(z), y, z], 0.006, h);
        self.tube(&on, &[fin(top - 0.08, high * 0.85, 0.02), fin(top, high * 1.1, 0.06), fin(top + 0.12, high * 0.85, 0.02)], fins, 0.0);
        self.tube(&on, &[fin(0.12, -high * 0.7, 0.015), fin(0.18, -high * 0.95, 0.045), fin(0.25, -high * 0.6, 0.015)], fins, 0.0);
        if far > 8.0 {
            return;
        }
        let on = Stand { sides: 6, ..on };
        let fan = sin_cos(f.beat * 0.6).0 * 0.03;
        for side in [-1.0f32, 1.0] {
            let x = sway(-0.24) + side * thick;
            self.bead(&on, [x + side * 0.03, -high * 0.45 + fan, -0.2], [0.045, 0.006, 0.05], fins);
            self.bead(&on, [sway(-0.41) + side * thick * 0.62, high * 0.12, -0.41], [0.012, 0.02, 0.02], WOOL);
            self.bead(&on, [sway(-0.41) + side * thick * 0.72, high * 0.12, -0.413], [0.009, 0.012, 0.012], DARK);
        }
    }

    /// A long, low head, a forward lower jaw and two opposing fins well
    /// back on the body. Dimensions are fractions of the fish's length.
    fn pike(&mut self, on: &Stand, f: &Fish, far: f32, sway: impl Fn(f32) -> f32) {
        let ring = |z: f32, y: f32, w: f32, h: f32| ([sway(z), y, z], w, h);
        let body = [
            ring(-0.489, 0.000, 0.024, 0.010),
            ring(-0.462, 0.002, 0.036, 0.016),
            ring(-0.396, 0.007, 0.040, 0.022),
            ring(-0.345, 0.009, 0.050, 0.045),
            ring(-0.265, 0.000, 0.058, 0.067),
            ring(-0.166, 0.000, 0.063, 0.080),
            ring(-0.050, 0.000, 0.064, 0.086),
            ring( 0.065, 0.000, 0.060, 0.081),
            ring( 0.165, 0.000, 0.054, 0.070),
            ring( 0.252, 0.000, 0.040, 0.055),
            ring( 0.327, 0.000, 0.023, 0.032),
            ring( 0.382, 0.000, 0.015, 0.022),
        ];
        self.tube(on, &body, block::MOSS, 0.0);
        let thin = Stand { sides: 4, ..*on };
        let belly = body.map(|(p, w, h)| (add(p, [0.0, -0.74 * h, 0.0]), w * 0.61, h * 0.32));
        self.tube(&thin, &belly[4..], WOOL, 0.0);
        // Forked tail, with a notch between the two swept tips.
        for dir in [-1.0, 1.0] {
            self.tube(&thin, &[
                ring(0.35, 0.008 * dir, 0.010, 0.016),
                ring(0.419, 0.035 * dir, 0.008, 0.044),
                ring(0.468, 0.057 * dir, 0.005, 0.049),
                ring(0.50, 0.104 * dir, 0.002, 0.012),
            ], FUR, 0.0);
        }
        self.tube(&thin, &[
            ring(0.155, 0.061, 0.009, 0.012), ring(0.217, 0.099, 0.007, 0.052),
            ring(0.275, 0.085, 0.005, 0.044), ring(0.315, 0.063, 0.002, 0.013),
        ], FUR, 0.0);
        self.tube(&thin, &[
            ring(0.186, -0.054, 0.008, 0.013), ring(0.248, -0.077, 0.006, 0.045),
            ring(0.31, -0.065, 0.003, 0.022),
        ], FUR, 0.0);
        let gape = if f.sprinting() { 0.028 } else { 0.003 * (1.0 + sin_cos(f.beat * 0.42).0) };
        self.tube(&thin, &[
            ring(-0.49, -0.011 - gape * 0.5, 0.025, 0.005 + gape * 0.5),
            ring(-0.421, -0.017 - gape * 0.3, 0.041, 0.007 + gape * 0.3),
            ring(-0.347, -0.023, 0.046, 0.004),
        ], DARK, 0.0);
        self.tube(on, &[
            ring(-0.5, -0.017 - gape, 0.022, 0.007),
            ring(-0.476, -0.024 - gape, 0.036, 0.011),
            ring(-0.393, -0.034 - gape * 0.45, 0.043, 0.016),
            ring(-0.303, -0.036, 0.042, 0.022),
        ], block::SAND, 0.0);
        if far >= 8.0 { return; }
        for side in [-1.0, 1.0] {
            // Pectoral and pelvic fins trail their roots as the trunk bends.
            for (z, w, y) in [(-0.235, 0.052, -0.032), (0.018, 0.036, -0.067)] {
                let fan = 0.042 + 0.017 * sin_cos(f.beat * 0.68 + z * 6.0).0;
                let fin = |t: f32, r: f32| {
                    let at = z + t * 0.111;
                    ([sway(at) + side * (w + fan * t), y - t * fan, at], r, r * 0.38)
                };
                self.tube(&thin, &[fin(0.0, 0.012), fin(0.68, 0.029), fin(1.0, 0.007)], FUR, 0.0);
            }
            let eye = sway(-0.355) + side * 0.044;
            self.bead(on, [eye, 0.020, -0.355], [0.010, 0.017, 0.018], SHIRT + 2);
            self.bead(on, [eye + side * 0.006, 0.020, -0.357], [0.007, 0.011, 0.011], DARK);
        }
        // Fit flat pale ovals to the flanks, interpolating the very same
        // rings as the skin. A mark moves with its scales as the tail beats.
        let mut dice = Random(f.id);
        let (u, v, s, t) = crate::textures::block_uv(block::SAND);
        let uv = [-(u + s) * 0.5, (v + t) * 0.5];
        let (sin, cos) = sin_cos(core::f32::consts::TAU / on.sides as f32);
        for i in 4..10 {
            let flank = |j: usize, side: f32, y: f32| {
                let (p, w, h) = body[j];
                let d = sub(body[j + 1].0, body[j - 1].0);
                let across = normalize([d[2], 0.0, -d[0]]);
                let r = w * (1.0 - y.abs() * (1.0 - cos) / sin) + 0.0015;
                add(add(p, scale(across, r * side)), [0.0, h * y, 0.0])
            };
            for side in [-1.0, 1.0] {
                for j in 0..3 {
                    let along = [0.23, 0.71, 0.42][j] + dice.around(0.07);
                    let up = [0.37, 0.17, -0.30][j] + dice.around(0.045);
                    let r = 0.093 + 0.069 * dice.unit();
                    let normal = on.turn.apply(normalize([side, up, 0.0]));
                    let dot = |x: f32, y: f32| {
                        let h = up + y * r * 0.73;
                        let a = flank(i, side, h);
                        let p = add(a, scale(sub(flank(i + 1, side, h), a), along + side * x * r));
                        add(on.pos, on.turn.apply(scale(p, on.size)))
                    };
                    let rim = [dot(-1., 0.), dot(-0.53, 1.), dot(0.53, 1.), dot(1., 0.), dot(0.53, -1.), dot(-0.53, -1.)];
                    for k in [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5] {
                        self.vertex(rim[k], uv, 1.0, normal, 0.0);
                    }
                }
            }
        }
    }

    /// Rods, lines, floats, rings and drops.
    pub(super) fn gear(&mut self, tackle: &Tackle, angling: &Angling, rods: &[(u32, V3, V3)]) {
        for &(id, pos, ahead) in rods {
            let (turn, p) = bow(pos, ahead, angling.line(id));
            let on = Stand { pos, turn, size: 1.0, hurt: false, sides: 8 };
            let way = normalize(sub(p[1], p[0]));
            let below = |k: f32| sub(p[0], scale(way, k));
            self.tube(&on, &[(below(0.3), 0.022, 0.022), (below(0.1), 0.019, 0.019), (p[0], 0.023, 0.023), (add(p[0], scale(way, 0.12)), 0.016, 0.016)], DARK, 0.0);
            // Never thinner than the picture can show it.
            let least = (length(sub(add(pos, turn.apply(p[4])), self.eye)) * 0.0013).min(0.04);
            let cane: [_; 9] = core::array::from_fn(|i| { let r = (0.0135 - i as f32 * 0.0012).max(least); (p[i], r, r) });
            // Those that rest in a fork are of light cane.
            self.tube(&on, &cane, if id >= crate::sim::pair::RESTS { STRAW } else { FUR }, 0.0);
            // The reel hangs below, its handle turns.
            let reel = add(below(0.02), [0.0, -0.065, 0.0]);
            let drum = |x: f32, r: f32| (add(reel, [x, 0.0, 0.0]), r, r);
            self.tube(&on, &[drum(-0.035, 0.044), drum(-0.025, 0.044), drum(-0.02, 0.03), drum(0.02, 0.03), drum(0.025, 0.044), drum(0.035, 0.044)], METAL, 0.0);
            let turns = angling.line(id).is_some_and(|l| l.reels) as u8 as f32 * tackle.count as f32 * 0.16;
            let (s, c) = sin_cos(turns % core::f32::consts::TAU);
            self.bead(&on, add(reel, [0.055, s * 0.045, c * 0.045]), [0.018, 0.014, 0.014], DARK);
        }
        for (id, knots) in &tackle.lines {
            for w in knots.windows(2) {
                let (a, b) = (w[0].0, w[1].0);
                let b = if (a[0] - b[0]).abs() + (a[2] - b[2]).abs() < 0.004 { [b[0] + 0.004, b[1], b[2]] } else { b };
                // As thin as the picture can show it.
                let thin = (length(sub(a, self.eye)) * 0.0011).clamp(0.0018, 0.02);
                crate::mesh::beam(&mut self.vertices, a, b, thin, thin * 2.0, WOOL);
            }
            let Some(l) = angling.line(*id).filter(|l| !matches!(l.state, State::Fight | State::Beast)) else { continue };
            // It leans to where the line pulls.
            let lean = scale(normalize(add(sub(knots[KNOTS - 3].0, l.float), [0.0, 0.6, 0.0])), 1.0);
            let on = self.at(l.float, 8);
            let along = |k: f32| scale(lean, k);
            self.tube(&on, &[(along(-0.12), 0.008, 0.008), (along(-0.08), 0.035, 0.035), (along(-0.03), 0.058, 0.058), (along(0.012), 0.062, 0.062)], WOOL, 0.0);
            self.tube(&on, &[(along(0.01), 0.062, 0.062), (along(0.05), 0.05, 0.05), (along(0.09), 0.022, 0.022), (along(0.19), 0.009, 0.009)], RED, 0.0);
        }
        for r in &tackle.rings {
            let life = r.age / (1.0 + r.strong);
            for (lag, part) in [(0.0, 1.0f32), (0.22, 0.6)] {
                let t = life - lag;
                if t > 0.0 {
                    self.ripple(r.at, 0.06 + t * (0.5 + r.strong * 0.9), 0.013 * part * (1.0 - life * 0.7) * (0.6 + r.strong * 0.5), life);
                }
            }
        }
        for d in &tackle.drops {
            let on = self.at(d.pos, 5);
            let r = 0.018 * (1.0 - d.age * 0.5);
            self.bead(&on, [0.0; 3], [r, r * 1.3, r], block::SNOW);
        }
    }

    /// A thin crest around a place on the water. It breaks up with `life`,
    /// until only a few glints are left.
    fn ripple(&mut self, at: V3, radius: f32, wide: f32, life: f32) {
        const PARTS: usize = 40;
        let (u0, v0, u1, v1) = crate::textures::block_uv(block::SNOW);
        let uv = [-(u0 + u1) * 0.5, (v0 + v1) * 0.5];
        let point = |k: usize, r: f32, y: f32| {
            let (s, c) = sin_cos((k % PARTS) as f32 / PARTS as f32 * core::f32::consts::TAU);
            let r = r * (1.0 + 0.025 * sin_cos((k % PARTS) as f32 / PARTS as f32 * 31.416 + at[0] * 5.0).0);
            add(at, [s * r, y, c * r])
        };
        for k in 0..PARTS {
            let glint = sin_cos(k as f32 * 2.399 + at[2] * 7.0).0 * 0.5 + 0.5;
            if glint < life * 1.25 {
                continue;
            }
            let wide = wide * (0.5 + glint * 0.7);
            let corners = [point(k, radius - wide, 0.012), point(k, radius + wide, 0.012), point(k + 1, radius + wide, 0.012), point(k + 1, radius - wide, 0.012)];
            for i in [0, 1, 2, 0, 2, 3] {
                self.vertex(corners[i], uv, 0.8, [0.0, 1.0, 0.0], 0.0);
            }
        }
    }
}
