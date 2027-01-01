//! The machines that shape the ground: steam excavator, rock mill and the
//! dredger with its chain of buckets. All look to +x. `Fleet` drives them
//! from their sheds to where they work.

use alloc::vec::Vec;

use super::models::Looker;
use super::scene::{middle, quarter_matrix, upon};
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use crate::math::*;
use crate::rules::{Kind, World};

/// Fields a second.
const SPEED: f32 = 1.1;
/// How far in front of it a machine digs.
const REACH: f32 = 1.0;
/// Farther than this nobody drives in front of the player.
const JUMP: f32 = 30.0;

/// One machine on its way.
struct Rig {
    shed: u16,
    kind: Kind,
    at: [f32; 2],
    turn: f32,
    /// The way it has gone, for its tracks.
    roll: f32,
    /// 0 rests or drives, 1 digs.
    work: f32,
    clock: f32,
}

#[derive(Default)]
pub(super) struct Fleet {
    rigs: Vec<Rig>,
    isle: Option<(u32, u8)>,
}

impl Fleet {
    pub fn step(&mut self, world: &World, dt: f32) {
        let isle = Some((world.seed, world.here));
        if self.isle != isle {
            (self.isle, self.rigs) = (isle, Vec::new());
        }
        self.rigs.retain(|r| world.building(r.shed).is_some_and(|b| b.kind == r.kind));
        for kind in [Kind::Digger, Kind::Miller, Kind::Dredger] {
            for (i, (n, b)) in world.all().filter(|(_, b)| b.kind == kind).enumerate() {
                let site = world.dig_site_at(n);
                let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
                let home = point(&m, [0.35, 0.1, 0.62]);
                let rest = -f32::from(b.turn) * PI / 2.0;
                let k = match self.rigs.iter().position(|r| r.shed == n) {
                    Some(k) => k,
                    None => {
                        self.rigs.push(Rig { shed: n, kind, at: [home[0], home[2]], turn: rest, roll: 0.0, work: 0.0, clock: f32::from(n) * 3.0 });
                        self.rigs.len() - 1
                    }
                };
                let rig = &mut self.rigs[k];
                let goal = site.filter(|_| b.work.is_some_and(|w| w.rate > 0)).map(|(at, side)| {
                    let look = match side {
                        Some(side) => -f32::from(side) * PI / 2.0,
                        // From the side of its shed, more than one of them around the corner.
                        None => atan2(-(at[1] - home[2]), at[0] - home[0]) + i as f32 * 1.3,
                    };
                    let back = if side.is_some() { 0.0 } else { REACH };
                    ([at[0] - cos(look) * back, at[1] + sin(look) * back], look)
                });
                let (to, look) = goal.unwrap_or(([home[0], home[2]], rest));
                let d = [to[0] - rig.at[0], to[1] - rig.at[1]];
                let far = sqrt(d[0] * d[0] + d[1] * d[1]);
                if dt <= 0.0 || far > JUMP {
                    (rig.at, rig.turn, rig.work) = (to, look, if goal.is_some() { 1.0 } else { 0.0 });
                    continue;
                }
                let step = (SPEED * dt).min(far);
                if far > 0.02 {
                    rig.at = [rig.at[0] + d[0] / far * step, rig.at[1] + d[1] / far * step];
                    rig.roll += step;
                }
                // Short ways it goes sideways on its tracks, as cranes do.
                let look = if far > 0.8 { atan2(-d[1], d[0]) } else { look };
                let off = look - rig.turn;
                let off = off - TAU * floor(off / TAU + 0.5);
                rig.turn += off.clamp(-2.0 * dt, 2.0 * dt);
                let busy = goal.is_some() && far < 0.8;
                rig.work = (rig.work + if busy { dt } else { -dt } * 1.5).clamp(0.0, 1.0);
                let pace = if kind == Kind::Digger { crate::rules::haul::spec(b.level).steps as f32 / 30.0 } else { 1.0 };
                rig.clock += dt * rig.work * pace;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], face: Face, t: f32, plain: bool, light: V3) {
        super::haulers::draw(world, by, s, [smoke, below], face, t, plain, light);
        for r in &self.rigs {
            let Some(b) = world.building(r.shed) else { continue };
            // In its yard it stands on the floor of the shed.
            let near = b.fields().any(|p| p == [floor(r.at[0]) as i32, floor(r.at[1]) as i32]);
            let y = world.height_at(r.at[0], r.at[1]) + if near { 0.1 } else { 0.02 };
            let at = [r.at[0], y, r.at[1]];
            let Some(dot) = by.dot(at, 2.0) else { continue };
            s.dot = dot;
            // On a cliff it does not stand upright on its nose.
            let mut m = upon(world, at, r.turn, 0.4);
            let flat = mul(&moved(at), &turned(1, r.turn));
            m[1] = m[1].clamp(flat[1] - 0.45, flat[1] + 0.45);
            s.within(m, |s| match r.kind {
                Kind::Digger => digger(s, b.level, r.clock, r.work, r.roll),
                Kind::Miller => miller(s, r.clock, r.work, r.roll),
                _ => dredger(s, r.clock, r.work, r.roll),
            });
            if !plain {
                below.below(at, r.turn, [1.3, 0.8], 0.7);
                let chimney = match r.kind { Kind::Digger => [-0.30, 1.02, -0.10], Kind::Miller => [-0.34, 0.95, 0.0], _ => [-0.36, 1.0, 0.10] };
                if r.work > 0.3 || r.roll > 0.0 && b.work.is_some() {
                    smoke.puffs(face, point(&m, chimney), t * 1.6 + f32::from(r.shed), true, 0.45, light);
                }
                if r.work > 0.5 && r.kind == Kind::Miller {
                    smoke.puffs(face, point(&m, [0.75, 0.35, 0.0]), t * 2.3, false, 0.35, light);
                }
            }
        }
    }
}

/// Tracks of iron plates that run as far as `roll`.
fn tracks(s: &mut Shape, long: f32, z: f32, roll: f32) {
    const R: f32 = 0.115;
    for side in [-z, z] {
        s.paint(IRON).block([0.0, 0.07, side], [long, 0.09, 0.09]);
        for x in [-long / 2.0, 0.0, long / 2.0] {
            let r = if x == 0.0 { 0.07 } else { R - 0.02 };
            s.within(mul(&moved([x, r + 0.02, side]), &turned(2, -roll / r)), |s| { s.paint(BRASS).wheel(r, 0.12, 5); });
        }
        if s.far() {
            s.paint(COAL).block([0.0, 0.0, side], [long + 0.2, 0.03, 0.15]).block([0.0, 2.0 * R - 0.02, side], [long, 0.03, 0.15]);
            continue;
        }
        // Plates all around, the same distance from each other.
        let whole = 2.0 * long + TAU * R;
        const N: usize = 20;
        for i in 0..N {
            let k = fract(i as f32 / N as f32 - roll / whole) * whole;
            let (x, y, a) = if k < long {
                (k - long / 2.0, 0.0, 0.0)
            } else if k < long + PI * R {
                let a = (k - long) / R;
                (long / 2.0 + sin(a) * R, R - cos(a) * R, a)
            } else if k < 2.0 * long + PI * R {
                (long / 2.0 - (k - long - PI * R), 2.0 * R, PI)
            } else {
                let a = (k - 2.0 * long - PI * R) / R + PI;
                (-long / 2.0 + sin(a) * R, R - cos(a) * R, a)
            };
            s.within(mul(&moved([x, y, side]), &turned(2, a)), |s| { s.paint(STEEL).of(BRUSHED).block([0.0, 0.0, 0.0], [whole / N as f32 * 0.86, 0.022, 0.17]).paint(IRON).block([0.0, -0.014, 0.0], [0.02, 0.016, 0.17]); });
        }
    }
}

/// A boiler that stands upright, with hoops, a chimney and a whistle.
fn boiler(s: &mut Shape, at: V3, r: f32, h: f32) {
    s.paint(BOILER).lathe(at, &[[0.0, r], [h * 0.82, r], [h * 0.94, r * 0.78], [h, r * 0.4], [h, 0.0]], 14, true);
    s.paint(BRASS).ring([at[0], at[1] + h * 0.12, at[2]], r, 0.014, 14).ring([at[0], at[1] + h * 0.78, at[2]], r, 0.014, 14);
    s.paint(STEEL).rivets([at[0], at[1] + h * 0.45, at[2]], r + 0.002, 0.013, 14);
    s.paint(FIRE).block([at[0] - r * 0.9, at[1] + h * 0.14, at[2]], [r * 0.3, h * 0.14, r * 0.7]);
    s.paint(IRON).lathe([at[0], at[1] + h * 0.96, at[2]], &[[0.0, 0.05], [0.26, 0.042], [0.27, 0.06], [0.31, 0.062], [0.31, 0.03]], 10, false);
    s.paint(COPPER).post([at[0] + r * 0.5, at[1] + h * 0.9, at[2]], 0.10, 0.012, 6);
}

fn cabin(s: &mut Shape, at: V3, [w, h, d]: V3) {
    s.paint(BOILER).block(at, [w, h * 0.46, d]);
    s.paint(STEEL);
    for i in 0..6 {
        let x = at[0] + (i as f32 / 5.0 - 0.5) * (w - 0.04);
        s.ball([x, at[1] + h * 0.42, at[2] + d / 2.0], [0.011; 3], 5).ball([x, at[1] + h * 0.42, at[2] - d / 2.0], [0.011; 3], 5);
    }
    s.paint(BRASS);
    for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
        s.block([at[0] + x * (w - 0.03), at[1] + h * 0.46, at[2] + z * (d - 0.03)], [0.025, h * 0.5, 0.025]);
    }
    s.paint(SHEET_ROOF).taper([at[0], at[1] + h * 0.95, at[2]], [w + 0.08, 0.06, d + 0.08], 0.8);
    s.within(mul(&moved([at[0], at[1] + h * 0.18, at[2]]), &sized([0.85; 3])), |s| super::actors::person(s, 1, 412, 0.0));
}

/// The four corners of the walking excavator lift in diagonal pairs.
fn feet(s: &mut Shape, roll: f32) {
    s.paint(IRON).block([0.0, 0.14, 0.0], [0.56, 0.08, 0.50]);
    for x in [-1.0, 1.0] {
        for z in [-1.0, 1.0] {
            let a = roll * 8.0 + if x == z { 0.0 } else { PI };
            let hip = [x * 0.21, 0.19, z * 0.20];
            let knee = [x * 0.38 + 0.06 * cos(a), 0.29, z * 0.28];
            let foot = [x * 0.37 + 0.14 * cos(a), 0.05 + 0.13 * sin(a).max(0.0), z * 0.32];
            s.paint(BOILER).tube(hip, knee, 0.08, 0.065, 8);
            s.paint(STEEL).tube(knee, foot, 0.045, 0.055, 8);
            s.paint(BRASS).ball(knee, [0.07; 3], 7);
            s.paint(IRON).taper(sub(foot, [0.0, 0.05, 0.0]), [0.30, 0.06, 0.19], 0.72);
            s.paint(GREEN_LIGHT).ball(add(knee, [0.0, 0.0, z * 0.055]), [0.025; 3], 6);
        }
    }
}

/// The wheel empties into the sloping belt under the boom.
fn buckets(s: &mut Shape, head: V3, t: f32, work: f32) {
    let tail = [-0.66, 0.48, head[2]];
    for z in [-0.09, 0.09] {
        let edge = [0.0, 0.0, z];
        s.paint(BRASS).tube(add(head, edge), add(tail, edge), 0.024, 0.024, 6);
        s.paint(IRON).tube([0.18, 0.04, z + head[2]], add(head, edge), 0.035, 0.035, 6);
    }
    s.paint(COAL).tube(head, tail, 0.11, 0.11, 4);
    if work > 0.4 {
        for i in 0..5 {
            let p = mix3(head, tail, fract(t * 0.6 + i as f32 / 5.0));
            s.paint(STONE).of(ROCK).ball(add(p, [0.0, 0.10, 0.0]), [0.07, 0.06, 0.08], 5);
        }
    }
    s.within(mul(&moved(head), &turned(2, -t * 1.2)), |s| {
        s.paint(IRON).wheel(0.27, 0.06, 8);
        for i in 0..8 {
            s.within(turned(2, i as f32 * TAU / 8.0), |s| {
                s.paint(BRASS).of(PLATE).taper([0.275, -0.075, 0.0], [0.13, 0.15, 0.20], 1.22);
                s.paint(STEEL).block([0.34, -0.08, 0.0], [0.04, 0.035, 0.22]);
            });
        }
        s.paint(COPPER).tube([0.0, 0.0, -0.15], [0.0, 0.0, 0.15], 0.07, 0.07, 8);
    });
}

/// The excavator: tracks or feet, a house that turns, boom and bucket.
fn digger(s: &mut Shape, level: u8, t: f32, work: f32, roll: f32) {
    if level == 4 {
        feet(s, roll);
    } else {
        tracks(s, 0.72, 0.25, roll);
    }
    s.paint(IRON).post([0.0, 0.20, 0.0], 0.05, 0.24, 14).paint(BRASS).ring([0.0, 0.25, 0.0], 0.24, 0.016, 18);
    // One round: down into the earth, up, to the side, empty, back.
    let k = fract(t / 4.0);
    let down = work * smooth(0.0, 0.25, k) * (1.0 - smooth(0.30, 0.45, k));
    let swing = work * 1.35 * smooth(0.45, 0.62, k) * (1.0 - smooth(0.78, 0.97, k));
    let tip = work * smooth(0.60, 0.70, k) * (1.0 - smooth(0.80, 0.95, k));
    s.within(mul(&moved([0.0, 0.26, 0.0]), &turned(1, swing)), |s| {
        s.paint(IRON).block([-0.10, 0.0, 0.0], [0.86, 0.05, 0.50]);
        boiler(s, [-0.30, 0.05, -0.10], 0.15, 0.46);
        cabin(s, [0.06, 0.05, 0.13], [0.30, 0.50, 0.24]);
        s.paint(IRON).block([-0.46, 0.05, 0.0], [0.14, 0.20, 0.46]).paint(BRASS).block([-0.46, 0.24, 0.0], [0.15, 0.02, 0.47]);
        s.within(mul(&moved([-0.02, 0.16, -0.17]), &turned(2, -t * 5.0 * work)), |s| { s.paint(BRASS).gear(0.10, 0.03, 12); });
        s.within(mul(&moved([-0.12, 0.10, -0.19]), &turned(2, t * 8.0 * work)), |s| { s.paint(COPPER).gear(0.055, 0.03, 8); });
        if level == 3 {
            buckets(s, [0.81, 0.31 - down * 0.23, -0.14], t, work);
            return;
        }
        // The boom, from its foot up to its head.
        let (foot, head) = ([0.24, 0.10, -0.05], [0.66, 0.66 - 0.16 * down, -0.05]);
        s.paint(IRON);
        for z in [-0.045, 0.045] {
            s.tube([foot[0], foot[1], foot[2] + z], [head[0], head[1], head[2] + z], 0.022, 0.018, 6);
        }
        for i in 1..5 {
            let p = mix3(foot, head, i as f32 / 5.0);
            s.paint(BRASS).tube([p[0], p[1], p[2] - 0.05], [p[0], p[1], p[2] + 0.05], 0.010, 0.010, 5);
        }
        if level >= 2 {
            for z in [-0.15, 0.05] {
                let a = [0.39, 0.04, z];
                let b = [head[0], head[1], z];
                let piston = mix3(a, b, 0.56);
                s.paint(COPPER).tube(a, piston, 0.045, 0.045, 8);
                s.paint(STEEL).tube(piston, b, 0.021, 0.021, 6);
                s.paint(BRASS).tube(b, head, 0.03, 0.03, 6);
            }
        } else {
            s.paint(COAL).tube([-0.18, 0.56, -0.05], head, 0.007, 0.007, 4).paint(IRON).tube([-0.18, 0.05, -0.05], [-0.18, 0.57, -0.05], 0.02, 0.015, 6);
        }
        s.paint(BRASS).tube([head[0], head[1], head[2] - 0.07], [head[0], head[1], head[2] + 0.07], 0.045, 0.045, 10);
        // The dipper hangs in the middle of the boom.
        let hinge = mix3(foot, head, 0.62);
        let hand = [0.92 + 0.08 * down, 0.34 - 0.52 * down + 0.10 * tip, -0.05];
        let back = sub(hinge, scale(normalize(sub(hand, hinge)), 0.20));
        s.paint(WOOD).tube(back, hand, 0.028, 0.028, 6).paint(BRASS).ball(hinge, [0.05; 3], 8);
        s.paint(COAL).tube(head, [hand[0], hand[1] + 0.08, hand[2]], 0.007, 0.007, 4);
        let angle = turned(2, 0.5 * down - 1.5 * tip);
        let size = if level >= 2 { 1.28 } else { 1.0 };
        s.within(mul(&moved(hand), &mul(&angle, &sized([size; 3]))), |s| {
            s.paint(BRASS).of(PLATE).taper([0.02, -0.12, 0.0], [0.17, 0.19, 0.22], 1.18);
            s.paint(IRON).ring([0.02, 0.07, 0.0], 0.10, 0.012, 10);
            for z in [-0.08, -0.027, 0.027, 0.08] {
                s.paint(STEEL).tube([0.10, 0.05, z], [0.17, 0.09, z], 0.016, 0.004, 5);
            }
            if k > 0.25 && k < 0.66 && work > 0.5 {
                s.paint([0.30, 0.22, 0.15, 0.0]).of(ROUGH).dome([0.02, 0.06, 0.0], [0.10, 0.07, 0.11], 8);
            }
        });
    });
}

/// The rock mill: a barrel on tracks with three toothed rings in front.
pub(super) fn miller(s: &mut Shape, t: f32, work: f32, roll: f32) {
    tracks(s, 0.80, 0.27, roll);
    s.paint(IRON).block([-0.05, 0.19, 0.0], [0.95, 0.06, 0.44]);
    let front = mul(&moved([0.0, 0.46, 0.0]), &turned(2, -PI / 2.0));
    s.within(front, |s| {
        s.paint(BOILER).lathe([0.0; 3], &[[-0.18, 0.0], [-0.18, 0.18], [0.30, 0.21], [0.36, 0.25], [0.44, 0.25], [0.44, 0.0]], 18, false);
        s.paint(BRASS);
        for x in [-0.12, 0.06, 0.24] {
            s.ring([0.0, x, 0.0], 0.20, 0.014, 18);
        }
        s.paint(STEEL).rivets([0.0, 0.40, 0.0], 0.252, 0.018, 18);
        // Three rings, every second one turns the other way.
        for (i, (x, r, n)) in [(0.47, 0.29, 16), (0.57, 0.21, 12), (0.66, 0.12, 8)].into_iter().enumerate() {
            let a = t * [2.2, -3.4, 5.0][i];
            s.within(mul(&moved([0.0, x, 0.0]), &turned(1, a)), |s| {
                s.paint(if i == 1 { BRASS } else { STEEL });
                s.within(turned(0, PI / 2.0), |s| { s.gear(r, 0.08, n); });
                if !s.far() {
                    for k in 0..n / 2 {
                        let b = k as f32 * TAU / (n / 2) as f32;
                        s.paint(IRON).tube([cos(b) * r * 0.86, 0.03, sin(b) * r * 0.86], [cos(b) * r, 0.10, sin(b) * r], 0.022, 0.0, 5);
                    }
                }
            });
        }
        s.paint(STEEL).tube([0.0, 0.66, 0.0], [0.0, 0.82, 0.0], 0.06, 0.0, 8);
    });
    boiler(s, [-0.34, 0.24, 0.0], 0.14, 0.40);
    cabin(s, [-0.10, 0.62, 0.0], [0.24, 0.42, 0.28]);
    for z in [-0.20, 0.20] {
        let k = 0.05 * sin(t * 7.0 + z * 9.0) * work;
        s.paint(COPPER).tube([-0.28, 0.36, z], [0.04, 0.36, z], 0.045, 0.045, 10).paint(STEEL).tube([0.04, 0.36, z], [0.20 + k, 0.36, z], 0.018, 0.018, 6);
        s.paint(LAMP).ball([0.30, 0.72, z * 0.9], [0.04; 3], 8).paint(BRASS).ring([0.30, 0.68, z * 0.9], 0.035, 0.012, 8);
    }
    // Rubble leaves on a belt at the back.
    s.paint(COAL).tube([-0.30, 0.14, 0.0], [-0.72, 0.30, 0.0], 0.05, 0.05, 4);
    for i in 0..4 {
        let k = fract(t * 0.5 + i as f32 / 4.0);
        if work > 0.3 {
            s.paint([0.40, 0.38, 0.35, 0.0]).of(ROCK).ball([mix(-0.32, -0.72, k), mix(0.20, 0.37, k), 0.0], [0.045, 0.035, 0.04], 5);
        }
    }
}

/// The dredger: a long arm around which a chain of buckets runs.
pub(super) fn dredger(s: &mut Shape, t: f32, work: f32, roll: f32) {
    tracks(s, 0.72, 0.27, roll);
    s.paint(IRON).block([-0.04, 0.19, 0.0], [0.90, 0.06, 0.50]);
    boiler(s, [-0.36, 0.25, 0.10], 0.13, 0.42);
    cabin(s, [-0.06, 0.25, 0.14], [0.28, 0.46, 0.22]);
    s.paint(IRON).block([-0.38, 0.25, -0.16], [0.16, 0.18, 0.16]);
    let lower = 0.55 - 0.75 * work;
    let (top, end) = ([0.10, 0.62, -0.12], [1.02, 0.12 + lower * 0.6, -0.12]);
    for z in [-0.06, 0.06] {
        s.paint(IRON).tube([top[0], top[1], top[2] + z], [end[0], end[1], end[2] + z], 0.018, 0.018, 6);
        s.tube([top[0], 0.22, top[2] + z], [top[0], top[1], top[2] + z], 0.022, 0.022, 6);
    }
    s.paint(COAL).tube([0.0, 0.98, -0.12], [end[0] - 0.2, end[1] + 0.12, -0.12], 0.008, 0.008, 4).paint(IRON).tube([0.08, 0.6, -0.12], [0.0, 1.0, -0.12], 0.022, 0.016, 6);
    let d = sub(end, top);
    let long = length(d);
    let u = scale(d, 1.0 / long);
    let up = [-u[1], u[0], 0.0];
    const R: f32 = 0.085;
    for (p, n) in [(top, 10), (end, 8)] {
        s.within(mul(&moved(p), &turned(2, -t * 1.6)), |s| { s.paint(BRASS).gear(R, 0.09, n); });
    }
    let whole = 2.0 * long + TAU * R;
    let count = if s.far() { 8 } else { 12 };
    for i in 0..count {
        let k = fract(i as f32 / count as f32 + t * 0.09) * whole;
        // Down along the upper side, around, and up again full of earth.
        let (p, a, full) = if k < long {
            (add(add(top, scale(u, k)), scale(up, R)), 0.0, false)
        } else if k < long + PI * R {
            let a = (k - long) / R;
            (add(end, add(scale(up, cos(a) * R), scale(u, sin(a) * R))), a, a > 1.6)
        } else if k < 2.0 * long + PI * R {
            (sub(add(top, scale(u, 2.0 * long + PI * R - k)), scale(up, R)), PI, true)
        } else {
            let a = (k - 2.0 * long - PI * R) / R + PI;
            (add(top, add(scale(up, cos(a) * R), scale(u, sin(a) * R))), a, false)
        };
        s.within(mul(&moved(p), &turned(2, atan2(u[1], u[0]) - a)), |s| {
            s.paint(BRASS).of(PLATE).taper([0.0, 0.0, 0.0], [0.11, 0.075, 0.15], 1.25);
            if full && work > 0.3 {
                s.paint([0.28, 0.21, 0.15, 0.0]).of(ROUGH).block([0.0, 0.07, 0.0], [0.09, 0.025, 0.12]);
            }
        });
    }
    // The chute where they are emptied.
    s.paint(COPPER).tube([0.0, 0.52, -0.16], [-0.10, 0.30, -0.42], 0.05, 0.075, 8);
}
