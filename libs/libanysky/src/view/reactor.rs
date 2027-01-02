//! The fusion chamber: a riveted ring of copper on eight pillars, pipes that
//! arch over it, glass full of lightning between them, and a boiler in the
//! middle with a window on the plasma. `model` stands still, `moving` is alive.

use super::dials::{case, needle, Dial};
use super::shape::*;
use super::skin;
use super::letters::DOT;
use super::sprites::{Face, Sprites};
use crate::math::*;

/// The hull: radius of the ring, height of its middle, half its width and height.
const RING: f32 = 1.35;
const MIDDLE: f32 = 1.02;
const WIDE: f32 = 0.68;
const TALL: f32 = 0.56;
/// The pipes reach their highest point here and hold the glass.
const ARCH: f32 = 1.58;
const TOP: f32 = 1.96;
const PILLARS: usize = 8;
const PILLAR: f32 = 2.1;
/// The boiler, its window and the halo.
const DRUM: f32 = 0.64;
const PANE: V3 = [0.0, 2.0, 0.745];
/// The plasma floats in a chamber between this wall and the pane.
const WALL: f32 = 0.672;
const CORE: f32 = 0.705;
/// Half the width of the pane, and how round its corners are.
const HALF: f32 = 0.35;
const ROUND: f32 = 0.10;
const HALO: f32 = 0.58;

const PLATES: Paint = [0.41, 0.245, 0.17, 0.80];
const SEAM: Paint = [0.17, 0.115, 0.09, 0.5];
const RUST: Paint = [0.33, 0.19, 0.15, 0.55];
const GOLD: Paint = [0.72, 0.52, 0.22, 0.95];
const EGG: Paint = [0.43, 0.42, 0.37, 0.0];
const GLASS: Paint = [1.0, 0.72, 0.46, 3.34];
/// Tube of glass, as thick as the copper allows.
const TUBE: f32 = 0.118;
const CLEAR: Paint = [0.90, 0.93, 0.88, 3.32];
/// Bulbs on brass feet in front, stacks of china with a ball of light behind.
const BULBS: [[f32; 2]; 4] = [[-1.72, 2.27], [1.72, 2.27], [-2.27, 1.72], [2.27, 1.72]];
const STACKS: [[f32; 2]; 2] = [[-1.72, -2.26], [1.72, -2.26]];
const BALL: f32 = 1.72;
const DARK: Paint = [0.07, 0.045, 0.035, 0.3];

pub const VENTS: &[(V3, bool)] = &[([-1.98, 1.5, 0.95], false), ([1.98, 1.5, -0.95], false), ([0.5, 2.75, -0.3], false)];

/// A place at this angle around the middle, 0 is the front.
fn polar(a: f32, r: f32, y: f32) -> V3 {
    [sin(a) * r, y, cos(a) * r]
}
/// The angle of a pillar. None stands right in front of the window.
fn pillar(k: usize) -> f32 {
    (k as f32 + 0.5) * TAU / PILLARS as f32
}
/// A point of the hull in the plane of its cross section: height and radius.
/// `p` is 0 outside, a quarter turn at the top.
fn hull(p: f32, out: f32) -> [f32; 2] {
    [MIDDLE + sin(p) * (TALL + out), RING + cos(p) * (WIDE + out)]
}
/// On the skin of the hull, +z looks away from it.
fn on_hull(a: f32, p: f32) -> M4 {
    let [y, r] = hull(p, 0.0);
    mul(&turned(1, a), &mul(&moved([0.0, y, r]), &turned(0, -atan2(sin(p) / TALL, cos(p) / WIDE))))
}
/// Too far away for sparks and small things, or a processor draws it all.
fn coarse(s: &Shape) -> bool {
    s.far() || s.thrift < 1.0
}
/// A band across the hull between two places of its cross section.
fn strap(s: &mut Shape, a: f32, [from, to]: [f32; 2], wide: f32, out: f32) {
    const STEPS: usize = 18;
    let x = wide / 2.0;
    s.within(turned(1, a), |s| {
        for k in 0..STEPS {
            let [p, q] = [k, k + 1].map(|k| mix(from, to, k as f32 / STEPS as f32));
            let at = |x: f32, p: f32, out: f32| { let [y, r] = hull(p, out); [x, y, r] };
            s.quad([at(-x, p, out), at(x, p, out), at(x, q, out), at(-x, q, out)]);
            if wide < 0.03 { continue; }
            s.quad([at(x, p, out), at(x, p, 0.0), at(x, q, 0.0), at(x, q, out)]);
            s.quad([at(-x, p, 0.0), at(-x, p, out), at(-x, q, out), at(-x, q, 0.0)]);
        }
    });
}
/// A wheel to turn by hand on a short spindle that looks to +z.
fn handwheel(s: &mut Shape, r: f32) {
    s.paint(BRASS).tube([0.0, 0.0, -0.02], [0.0, 0.0, 0.10], r * 0.28, r * 0.2, 8);
    s.within(mul(&moved([0.0, 0.0, 0.10]), &turned(0, PI / 2.0)), |s| { s.ring([0.0; 3], r, r * 0.16, 14); });
    for k in 0..3 {
        s.within(mul(&moved([0.0, 0.0, 0.10]), &turned(2, k as f32 * PI / 3.0)), |s| { s.block([0.0, -r, 0.0], [r * 0.17, r * 2.0, r * 0.17]); });
    }
}
/// A flange that looks to +z.
fn flange(s: &mut Shape, r: f32) {
    s.paint(BRASS).tube([0.0, 0.0, -0.02], [0.0, 0.0, 0.03], r, r, 12).tube([0.0, 0.0, 0.03], [0.0, 0.0, 0.08], r * 0.6, r * 0.55, 10);
}

fn platform(s: &mut Shape) {
    s.paint(IRON).lathe([0.0, 0.1, 0.0], &[[0.0, 2.38], [0.24, 2.38]], 32, false);
    s.paint([0.21, 0.21, 0.23, 0.7]).of(skin::PLATE).lathe([0.0, 0.3, 0.0], &[[0.0, 2.36], [0.0, 0.3]], 32, false);
    // A bead of gold runs around the edge.
    s.paint(GOLD).lathe([0.0, 0.26, 0.0], &[[0.0, 2.38], [0.02, 2.44], [0.09, 2.455], [0.15, 2.41], [0.16, 2.34], [0.12, 2.28], [0.04, 2.27]], 36, true);
    s.paint(BRASS).rivets([0.0, 0.18, 0.0], 2.385, 0.06, 28);
    for r in [0.95, 1.65] {
        s.paint(COAL).ring([0.0, 0.3, 0.0], r, 0.012, 32);
    }
}

fn body(s: &mut Shape) {
    let mut profile = [[0.0f32; 2]; 25];
    for (k, p) in profile.iter_mut().enumerate() {
        // From the inside below around the outside and back.
        *p = hull(-PI * 0.75 + k as f32 * TAU / 24.0, 0.0);
    }
    s.paint(PLATES).of(skin::PLATE).lathe([0.0; 3], &profile, 32, true);
    for k in 0..48 {
        if k % 6 != 0 {
            s.paint(SEAM).of(skin::PLAIN);
            strap(s, k as f32 * TAU / 48.0, [-1.2, 2.3], 0.016, 0.008);
        }
    }
    // Two hoops around the outside, a plate with rivets between them.
    for p in [-0.10, -0.42] {
        let [y, r] = hull(p, 0.0);
        s.paint(BRASS).lathe([0.0, y - 0.035, 0.0], &[[0.0, r - 0.02], [0.0, r + 0.03], [0.07, r + 0.03], [0.07, r - 0.02]], 32, false);
        if s.fine { s.rivets([0.0, y, 0.0], r + 0.032, 0.036, 72); }
    }
    for p in [0.42, 1.02] {
        let [y, r] = hull(p, 0.004);
        s.paint(PLATES).rivets([0.0, y, 0.0], r, 0.034, 96);
    }
    // Decorated straps, each under a holder of the glass.
    for k in 0..PILLARS {
        let a = k as f32 * TAU / PILLARS as f32;
        s.paint(BRASS);
        strap(s, a, [-1.1, 2.0], 0.15, 0.022);
        s.paint(SEAM).of(skin::PLAIN);
        strap(s, a, [-0.02, 1.9], 0.085, 0.028);
        for i in 0..9 {
            s.within(mul(&on_hull(a, 0.08 + i as f32 * 0.19), &moved([0.0, 0.0, 0.028])), |s| {
                s.within(turned(2, PI / 4.0), |s| { s.paint(GOLD).block([0.0, -0.024, 0.0], [0.048, 0.048, 0.016]); });
                for x in [-0.06, 0.06] { s.paint(BRASS).ball([x, 0.05, 0.0], [0.011; 3], 5); }
            });
        }
        s.within(on_hull(a, -0.26), |s| {
            s.paint(BRASS).block([0.0, -0.13, 0.02], [0.24, 0.26, 0.05]);
            s.within(moved([0.0, 0.0, 0.045]), |s| flange(s, 0.065));
        });
    }
}

/// Pillars, the pipes that rise from them, and the glass between.
fn arches(s: &mut Shape) {
    let mut path = [[0.0f32; 3]; 16];
    for (k, p) in path.iter_mut().enumerate() {
        let u = PI * (k as f32 - 1.0) / 14.0;
        *p = if k == 0 { [0.0, 1.2, PILLAR] } else { [0.0, 1.38 + sin(u) * (TOP - 1.38), ARCH + cos(u) * (PILLAR - ARCH)] };
    }
    for k in 0..PILLARS {
        s.within(turned(1, pillar(k)), |s| {
            s.paint(RUST).of(skin::PLATE).block([0.0, 0.3, PILLAR], [0.32, 0.95, 0.32]);
            for y in [0.3, 0.74, 1.19] {
                s.paint(RUST).of(skin::BRUSHED).block([0.0, y, PILLAR], [0.36, 0.06, 0.36]);
            }
            if s.fine {
                for (x, y) in [(-0.12, 0.42), (0.12, 0.42), (-0.12, 0.68), (0.12, 0.68), (-0.12, 0.86), (0.12, 0.86), (-0.12, 1.13), (0.12, 1.13)] {
                    s.paint(COPPER).ball([x, y, PILLAR + 0.16], [0.018; 3], 5).ball([0.16, y, PILLAR + x], [0.018; 3], 5).ball([-0.16, y, PILLAR + x], [0.018; 3], 5);
                }
            }
            s.within(moved([0.0, 0.99, PILLAR + 0.16]), |s| handwheel(s, 0.095));
            s.paint(COPPER).sweep(&path, 0.135, [1.0, 0.0, 0.0], 10);
            // Collars, and a winding of copper on the outer leg.
            let along = |s: &mut Shape, i: usize, part: f32, half: f32, r: f32| {
                let (p, q) = (path[i], path[i + 1]);
                let (at, d) = (mix3(p, q, part), scale(normalize(sub(q, p)), half));
                s.tube(sub(at, d), add(at, d), r, r, 12);
            };
            s.paint(BRASS);
            for (i, part) in [(0, 0.3), (1, 0.6), (4, 0.6), (9, 0.5), (11, 0.9), (13, 0.5)] {
                along(s, i, part, 0.028, 0.165);
            }
            if !coarse(s) {
                for w in 0..8 {
                    let u = 2.35 + w as f32 * 0.27;
                    s.paint([0.66, 0.36, 0.24, 0.95]).of(skin::BRUSHED);
                    along(s, u as usize, fract(u), 0.02, 0.157);
                }
            }
            s.paint(BRASS).tube([-0.13, TOP, ARCH], [0.13, TOP, ARCH], 0.141, 0.141, 12);
        });
        // The glass runs straight to the next pipe, held in the middle.
        let (a, b) = (pillar(k), pillar(k + 1));
        let (p, q) = (polar(a, ARCH, TOP), polar(b, ARCH, TOP));
        let d = normalize(sub(q, p));
        for (at, half) in [(add(p, scale(d, 0.145)), 0.025), (mix3(p, q, 0.5), 0.036), (sub(q, scale(d, 0.145)), 0.025)] {
            s.paint(BRASS).tube(sub(at, scale(d, half)), add(at, scale(d, half)), 0.145, 0.145, 12);
        }
        let foot = (a + b) / 2.0;
        let r = ARCH * cos(PI / PILLARS as f32);
        s.paint(BRASS).tube(polar(foot, r, 1.5), polar(foot, r, TOP - 0.1), 0.045, 0.035, 8);
        s.paint(GLASS).of(skin::PLAIN).tube(add(p, scale(d, 0.16)), sub(q, scale(d, 0.16)), TUBE, TUBE, 12);
    }
}

fn boiler(s: &mut Shape) {
    s.paint(COPPER).of(skin::PLATE).lathe([0.0; 3], &[[0.3, DRUM], [2.52, DRUM]], 20, false);
    s.paint(COPPER).dome([0.0, 2.52, 0.0], [0.69, 0.56, 0.69], 20);
    for (y, r) in [(1.5, 0.03), (2.5, 0.045)] {
        s.paint(BRASS).ring([0.0, y, 0.0], DRUM + 0.02, r, 24);
    }
    s.paint(BRASS).rivets([0.0, 2.56, 0.0], DRUM + 0.04, 0.04, 30).rivets([0.0, 1.56, 0.0], DRUM + 0.005, 0.036, 26);
    for k in 0..2 {
        s.within(turned(1, k as f32 * PI), window);
    }
    for side in [-1.0, 1.0] {
        // From the dome down into the hull.
        let bend = [[side * 0.56, 2.66, 0.14], [side * 0.72, 2.66, 0.14], [side * 0.785, 2.635, 0.14], [side * 0.81, 2.57, 0.14], [side * 0.81, 1.3, 0.14]];
        s.paint(COPPER).sweep(&bend, 0.05, [0.0, 0.0, 1.0], 8);
        for y in [1.62, 2.1, 2.5] { s.paint(BRASS).post([side * 0.81, y, 0.14], 0.06, 0.07, 8); }
        s.paint(BRASS).tube([side * 0.36, 2.88, -0.2], [side * 0.50, 3.03, -0.28], 0.04, 0.03, 8).ball([side * 0.50, 3.03, -0.28], [0.05; 3], 8);
        s.tube([side * 0.42, 3.07, -0.28], [side * 0.58, 2.99, -0.28], 0.014, 0.014, 5);
    }
}

/// A window on the plasma. Its frame stands out of the drum.
fn window(s: &mut Shape) {
    const FRAME: Paint = [0.47, 0.325, 0.165, 0.90];
    const WIDTH: f32 = 0.085;
    let [x, y, z] = PANE;
    let (mid, whole) = (HALF + WIDTH / 2.0, 2.0 * (HALF + WIDTH));
    s.paint(FRAME).of(skin::PLAIN);
    for side in [-1.0, 1.0] {
        s.block([x + side * mid, y - HALF - WIDTH, 0.60], [WIDTH, whole, 0.32]);
        s.block([x, y + side * mid - WIDTH / 2.0, 0.60], [whole, WIDTH, 0.32]);
    }
    s.paint(DARK).of(skin::PLAIN).quad([[x - HALF, y - HALF, WALL - 0.006], [x + HALF, y - HALF, WALL - 0.006], [x + HALF, y + HALF, WALL - 0.006], [x - HALF, y + HALF, WALL - 0.006]]);
    // The opening has round corners.
    const STEPS: usize = 6;
    s.paint(FRAME).of(skin::PLAIN);
    for k in 0..4 {
        s.within(mul(&moved([x, y, 0.0]), &turned(2, k as f32 * PI / 2.0)), |s| {
            let c = HALF - ROUND;
            let arc = |i: usize, z: f32| { let a = i as f32 / STEPS as f32 * PI / 2.0; [c + cos(a) * ROUND, c + sin(a) * ROUND, z] };
            let front = 0.759;
            for i in 0..STEPS {
                s.tri([[HALF, HALF, front], arc(i + 1, front), arc(i, front)], [[0.0, 0.0, 1.0]; 3]);
                s.quad([arc(i, front), arc(i + 1, front), arc(i + 1, WALL), arc(i, WALL)]);
            }
        });
    }
    s.paint(BRASS);
    for k in 0..4 {
        s.within(mul(&moved([x, y, 0.0]), &turned(2, k as f32 * PI / 2.0)), |s| {
            for i in 0..6 { s.ball([mid, (i as f32 - 2.5) * 0.145, 0.762], [0.017, 0.017, 0.013], 6); }
        });
    }
    s.paint([1.0, 0.93, 0.86, 3.05]).of(skin::PLAIN).quad([[x - HALF, y - HALF, z], [x + HALF, y - HALF, z], [x + HALF, y + HALF, z], [x - HALF, y + HALF, z]]);
}

const GAUGE: f32 = 0.125;
/// Steam, current and load by turns, one beside each strap.
fn dials() -> [(M4, Dial); PILLARS] {
    core::array::from_fn(|k| {
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        (on_hull(k as f32 * TAU / PILLARS as f32 + side * 0.19, 0.36), [Dial::Steam, Dial::Power, Dial::Load][k % 3])
    })
}

/// Gauges, wheels and small pipes on the outside of the hull.
fn fittings(s: &mut Shape) {
    for (m, dial) in dials() { s.within(m, |s| case(s, dial, GAUGE)); }
    for k in 0..PILLARS {
        let a = k as f32 * TAU / PILLARS as f32;
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        s.within(on_hull(a + side * 0.20, -0.72), |s| handwheel(s, 0.10));
        // Two pipes side by side from flange to wheel.
        for (n, off) in [0.14, 0.255].into_iter().enumerate() {
            let a = a - side * off;
            s.within(on_hull(a, 0.22), |s| flange(s, 0.075));
            let [[y0, r0], [y1, r1], [y2, r2]] = [hull(0.22, 0.09), hull(-0.2, 0.09), hull(-0.72, 0.06)];
            s.paint(COPPER).tube(polar(a, r0, y0), polar(a, r1, y1), 0.027, 0.027, 8).tube(polar(a, r1, y1), polar(a, r2, y2), 0.027, 0.027, 8);
            s.paint(BRASS).ball(polar(a, r0, y0), [0.042; 3], 8).ball(polar(a, r1, y1), [0.038; 3], 8);
            s.within(on_hull(a, -0.72), |s| if n == 0 { handwheel(s, 0.075) } else { flange(s, 0.06) });
        }
    }
}

/// Posts with cracked stone eggs at the corners and ropes between them.
fn fence(s: &mut Shape) {
    const AT: f32 = 2.2;
    const HIGH: f32 = 1.5;
    for (x, z) in [(-AT, -AT), (AT, -AT), (-AT, AT), (AT, AT)] {
        s.paint(IRON).of(skin::PLATE).post([x, 0.1, z], HIGH - 0.1, 0.10, 12);
        for y in [0.1, 0.78, HIGH - 0.06] { s.paint(IRON).of(skin::BRUSHED).post([x, y, z], 0.05, 0.118, 12); }
        s.paint(EGG).ball([x, HIGH + 0.17, z], [0.135, 0.21, 0.135], 12);
        // The crack looks outwards.
        let out = if x > 0.0 { 1.0 } else { -1.0 };
        let crack = [[0.02, 0.33], [0.05, 0.24], [0.01, 0.17], [0.04, 0.08]].map(|[u, y]| {
            let v = (y - 0.17) / 0.21;
            [x + out * u, HIGH + y, z + signum(z) * sqrt((0.135 * 0.135 * (1.0 - v * v) - u * u).max(0.0))]
        });
        for p in crack.windows(2) { s.paint(COAL).of(skin::PLAIN).tube(p[0], p[1], 0.006, 0.006, 3); }
    }
    // The front stays open.
    for (from, to) in [([-AT, AT], [-AT, -AT]), ([-AT, -AT], [AT, -AT]), ([AT, -AT], [AT, AT])] {
        let mut rope = [[0.0f32; 3]; 11];
        for (k, p) in rope.iter_mut().enumerate() {
            let u = k as f32 / 10.0;
            *p = [mix(from[0], to[0], u), HIGH - 0.06 - 0.34 * 4.0 * u * (1.0 - u), mix(from[1], to[1], u)];
        }
        let d = normalize([to[0] - from[0], 0.0, to[1] - from[1]]);
        s.paint(COAL).sweep(&rope, 0.022, [d[2], 0.0, -d[0]], 6);
    }
}
fn signum(x: f32) -> f32 {
    if x < 0.0 { -1.0 } else { 1.0 }
}

/// Glass bulbs with a wire inside, and stacks of china rings.
fn glassware(s: &mut Shape) {
    for [x, z] in BULBS {
        s.paint(IRON).lathe([x, 0.1, z], &[[0.0, 0.20], [0.07, 0.20], [0.09, 0.17]], 14, false);
        s.paint(BRASS).lathe([x, 0.18, z], &[[0.0, 0.18], [0.07, 0.18], [0.09, 0.15], [0.09, 0.0]], 14, false).rivets([x, 0.22, z], 0.182, 0.026, 10);
        s.post([x, 0.26, z], 0.10, 0.045, 8);
        for side in [-0.055, 0.055] { s.paint(COPPER).tube([x + side * 0.5, 0.34, z], [x + side, 0.60, z], 0.008, 0.008, 4); }
        s.paint(CLEAR).of(skin::PLAIN).lathe([x, 0.27, z], &[[0.0, 0.145], [0.24, 0.150], [0.34, 0.140], [0.42, 0.105], [0.465, 0.055], [0.48, 0.0]], 14, true);
        s.paint(BRASS).ball([x, 0.765, z], [0.024; 3], 6);
    }
    for [x, z] in STACKS {
        s.paint(IRON).lathe([x, 0.1, z], &[[0.0, 0.20], [0.10, 0.20], [0.13, 0.13]], 14, false);
        for k in 0..7 {
            let r = 0.205 - k as f32 * 0.014;
            s.paint([0.43, 0.38, 0.27, 0.25]).of(skin::PLAIN).ball([x, 0.31 + k as f32 * 0.165, z], [r, 0.092, r], 12);
        }
        s.paint(BRASS).post([x, 1.40, z], 0.18, 0.06, 10).ring([x, 1.58, z], 0.075, 0.022, 12);
        s.paint([1.0, 0.86, 0.50, 3.20]).of(skin::PLAIN).ball([x, BALL, z], [0.135; 3], 12);
    }
}

pub fn model(s: &mut Shape) {
    platform(s);
    body(s);
    arches(s);
    boiler(s);
    fittings(s);
    fence(s);
    glassware(s);
}

/// The way of a lightning from one place to another, another one for every seed.
fn jag([a, b]: [V3; 2], steps: usize, wild: f32, seed: u32) -> impl Iterator<Item = [V3; 2]> {
    let at = move |k: usize| {
        let p = mix3(a, b, k as f32 / steps as f32);
        if k == 0 || k == steps { return p; }
        core::array::from_fn(|i| p[i] + (unit(hash(seed.wrapping_mul(31).wrapping_add((k * 3 + i) as u32))) - 0.5) * 2.0 * wild)
    };
    (0..steps).map(move |k| [at(k), at(k + 1)])
}

pub fn moving(s: &mut Shape, t: f32, light: f32) {
    // Two wheels of a clockwork on the front of the hull.
    for (a, r, teeth, turn) in [(-0.60, 0.115, 12, t), (-0.495, 0.10, 10, -t * 1.2)] {
        s.within(mul(&on_hull(a, 0.10), &mul(&moved([0.0, 0.0, 0.06]), &turned(2, turn))), |s| { s.paint(BRASS).gear(r, 0.035, teeth); });
    }
    for (k, (m, dial)) in dials().into_iter().enumerate() {
        let k = k as f32;
        let value = light * (0.66 + 0.07 * sin(t * 0.9 + k * 1.7) + 0.015 * sin(t * 9.0 + k));
        s.within(m, |s| needle(s, dial, GAUGE, value));
    }
    let beat = light * (0.88 + 0.12 * sin(t * 11.0));
    // Without plasma the halo lies on the dome.
    s.within(mul(&moved([0.0, halo(t, light), 0.0]), &turned(1, t * 0.5)), |s| {
        s.paint(if light > 0.0 { [1.0, 0.46, 0.10, 1.0 + 0.55 * beat] } else { BRASS }).ring([0.0; 3], HALO, 0.036, 20);
    });
    if light <= 0.0 {
        return;
    }
    // Where a processor draws it all, bodies stand for the light of `shine`.
    let simple = s.thrift < 1.0;
    let hot = [1.0, 0.62, 0.20, 1.0 + 0.92 * beat];
    for k in 0..PILLARS {
        let r = if simple { 0.06 } else { 0.014 };
        s.paint(hot).tube(polar(pillar(k), ARCH, TOP), polar(pillar(k + 1), ARCH, TOP), r, r, 5);
    }
    for [x, z] in STACKS {
        s.paint(hot).ball([x, BALL, z], [0.07; 3], 8);
    }
    for [x, z] in BULBS {
        s.paint(hot).tube([x - 0.055, 0.60, z], [x + 0.055, 0.60, z], 0.008, 0.008, 4);
    }
    for side in 0..2 {
        s.within(turned(1, side as f32 * PI), |s| {
            let ([x, y, _], w) = (PANE, HALF);
            s.paint([0.27, 0.10, 0.045, 1.0 + 0.34 * beat]).quad([[x - w, y - w, WALL], [x + w, y - w, WALL], [x + w, y + w, WALL], [x - w, y + w, WALL]]);
            if simple {
                for (k, (r, c)) in [(0.32, [1.0, 0.50, 0.08]), (0.28, [0.66, 0.20, 0.03]), (0.18, [1.0, 0.42, 0.08]), (0.09, [1.0, 0.92, 0.66])].into_iter().enumerate() {
                    let at = WALL + 0.004 + k as f32 * 0.004;
                    s.paint([c[0], c[1], c[2], 1.7 + 0.25 * beat]).tube([x, y, at], [x, y, at + 0.003], r, r, 16);
                }
            }
        });
    }
}
/// How high the halo floats.
fn halo(t: f32, light: f32) -> f32 {
    if light > 0.0 { 3.38 + 0.03 * sin(t * 1.7) } else { 2.86 }
}

const WHITE: V3 = [1.0, 0.90, 0.72];
const YELLOW: V3 = [1.0, 0.66, 0.20];
const ORANGE: V3 = [1.0, 0.43, 0.10];

/// Soft light, seen from `eye`, in the place `m` of a building.
struct Light<'a> {
    out: &'a mut Sprites,
    face: Face,
    eye: V3,
    m: M4,
    much: f32,
}
impl Light<'_> {
    fn dot(&mut self, p: V3, size: f32, c: V3, k: f32, nearer: f32) {
        let p = point(&self.m, p);
        // A little nearer to the eye, or the brass around it cuts through.
        self.out.dot(self.face, add(p, scale(normalize(sub(self.eye, p)), nearer)), size, [c[0], c[1], c[2], k * self.much]);
    }
    /// A glowing line that shows its broad side.
    fn streak(&mut self, [a, b]: [V3; 2], wide: f32, c: V3, k: f32) {
        let (a, b) = (point(&self.m, a), point(&self.m, b));
        let (mid, way) = (mix3(a, b, 0.5), sub(b, a));
        let long = length(way);
        if long < 1e-4 { return; }
        let up = scale(way, 1.0 / long);
        let right = normalize(cross(up, sub(self.eye, mid)));
        // Soft ends reach into the next piece.
        self.out.card((right, up), mid, [wide, long * 1.5 + wide * 0.5], DOT, [c[0], c[1], c[2], k * self.much]);
    }
    fn bolt(&mut self, ends: [V3; 2], steps: usize, wild: f32, wide: f32, seed: u32) {
        for p in jag(ends, steps, wild, seed) {
            self.streak(p, wide * 3.2, ORANGE, 0.34);
            self.streak(p, wide, WHITE, 1.0);
        }
    }
}

/// All light of a chamber at work: the core behind the panes, lightning in the
/// glass and around the halo.
pub fn shine(out: &mut Sprites, face: Face, eye: V3, m: &M4, t: f32, warm: f32, simple: bool) {
    let far = length(sub(eye, point(m, [0.0, 2.0, 0.0])));
    let rich = !simple && far < 26.0;
    let mut l = Light { out, face, eye, m: *m, much: (0.72 + 0.28 * warm) * (0.94 + 0.06 * sin(t * 11.0)) };
    // Sparks jump to new places some times a second.
    let tick = (t * 13.0) as u32;
    for side in 0..2u32 {
        l.m = mul(m, &turned(1, side as f32 * PI));
        let [x, y, z] = PANE;
        let to_eye = normalize(sub(eye, point(&l.m, PANE)));
        let seen = dot(to_eye, normalize(direction(&l.m, [0.0, 0.0, 1.0])));
        if seen <= 0.03 {
            continue;
        }
        if rich {
            core_light(&mut l, t, tick + side * 7919);
        }
        l.dot([x, y, z], 1.9, ORANGE, 0.26 * seen, 0.16);
    }
    l.m = *m;
    for k in 0..PILLARS {
        let (p, q) = (polar(pillar(k), ARCH, TOP), polar(pillar(k + 1), ARCH, TOP));
        for (from, to) in [(0.14, 0.47), (0.53, 0.86)] {
            let ends = [mix3(p, q, from), mix3(p, q, to)];
            l.streak(ends, 0.42, ORANGE, 0.30);
            l.streak(ends, 0.20, YELLOW, 0.34);
            if !rich { continue; }
            l.streak(ends, 0.05, WHITE, 0.55);
            for n in 0..4u32 {
                // Each one clings to another side of the glass.
                let seed = hash(tick + n * 977 + k as u32 * 53 + (from * 100.0) as u32);
                l.bolt(ends, 7, 0.062, if n == 0 { 0.026 } else { 0.015 }, seed);
            }
        }
    }
    let high = halo(t, 1.0);
    for k in 0..16 {
        let at = |k: i32| polar(k as f32 * TAU / 16.0, HALO, high);
        l.streak([at(k), at(k + 1)], 0.30, ORANGE, 0.30);
        l.streak([at(k), at(k + 1)], 0.075, YELLOW, 0.50);
    }
    // Its light lies on the dome.
    for k in 0..12 { l.dot(polar(k as f32 * TAU / 12.0, 0.40, 2.99), 0.36, ORANGE, 0.16, 0.05); }
    if rich {
        const STEPS: u32 = 36;
        for strand in 0..2u32 {
            let at = |k: u32| {
                let k = k % STEPS;
                let (h, a) = (hash(tick + k * 71 + strand * 5003), k as f32 * TAU / STEPS as f32);
                polar(a, HALO + (unit(h) - 0.42) * 0.17, high + (unit(hash(h)) - 0.5) * 0.17)
            };
            for k in 0..STEPS {
                l.streak([at(k), at(k + 1)], 0.060, ORANGE, 0.34);
                l.streak([at(k), at(k + 1)], 0.019, WHITE, 0.95);
                let h = hash(tick + k * 13 + strand * 7);
                if h % 5 == 0 {
                    let a = (k as f32 + unit(h)) * TAU / STEPS as f32;
                    l.bolt([at(k), polar(a, HALO + 0.20, high + (unit(hash(h)) - 0.4) * 0.24)], 3, 0.03, 0.013, h);
                }
            }
        }
    }
    for (n, [x, z]) in STACKS.into_iter().enumerate() {
        l.dot([x, BALL, z], 0.40, YELLOW, 0.60, 0.16);
        l.dot([x, BALL, z], 1.1, ORANGE, 0.26, 0.16);
        for k in 0..if rich { 4u32 } else { 0 } {
            let h = hash(tick / 2 + k * 37 + n as u32 * 401);
            let a = unit(h) * TAU;
            l.bolt([[x, BALL, z], [x + cos(a) * 0.12, BALL + (unit(hash(h)) - 0.3) * 0.13, z + sin(a) * 0.12]], 3, 0.018, 0.012, h);
        }
    }
    for (n, [x, z]) in BULBS.into_iter().enumerate() {
        l.dot([x, 0.60, z], 0.36, YELLOW, 0.34, 0.16);
        if rich { l.bolt([[x - 0.055, 0.60, z], [x + 0.055, 0.60, z]], 4, 0.025, 0.014, hash(tick + n as u32 * 61)); }
    }
}

/// The burning core behind a pane: marbled embers, a ring of gold, lightning
/// that branches, and a white star without an edge.
fn core_light(l: &mut Light, t: f32, tick: u32) {
    let [x, y, _] = PANE;
    let w = HALF - 0.02;
    // Nothing shines through the round corners of the frame.
    let at = |a: f32, r: f32, z: f32| {
        let (u, v) = ((cos(a) * r).clamp(-w, w), (sin(a) * r).clamp(-w, w));
        let over = ((u.abs() - w + ROUND).max(0.0), (v.abs() - w + ROUND).max(0.0));
        let d = sqrt(over.0 * over.0 + over.1 * over.1);
        let k = if d > ROUND { (w - ROUND + over.0 * ROUND / d) / u.abs().max(1e-3) } else { 1.0 };
        let n = if d > ROUND { (w - ROUND + over.1 * ROUND / d) / v.abs().max(1e-3) } else { 1.0 };
        [x + u * k.min(1.0), y + v * n.min(1.0), z]
    };
    // Veins of fire that drift slowly, dark between them.
    for k in 0..64u32 {
        let h = hash(k * 271 + 5);
        let a = unit(h) * TAU + t * 0.10 * (if h & 1 == 0 { 1.0 } else { -1.0 });
        let r = 0.10 + 0.34 * sqrt(unit(hash(h)));
        let b = a + (unit(hash(h ^ 3)) - 0.5) * 1.1;
        let q = (r + (unit(hash(h ^ 5)) - 0.5) * 0.22).clamp(0.06, 0.46);
        let flicker = 0.5 + 0.5 * sin(t * (1.0 + unit(h) * 2.0) + k as f32);
        for p in jag([at(a, r, WALL + 0.008), at(b, q, WALL + 0.008)], 4, 0.016, h) {
            if p.iter().any(|p| (p[0] - x).abs().max((p[1] - y).abs()) > w - 0.02) { continue; }
            l.streak(p, 0.075, ORANGE, 0.17 + 0.15 * flicker);
            l.streak(p, 0.013, YELLOW, 0.26 + 0.34 * flicker);
        }
    }
    const STEPS: u32 = 40;
    for strand in 0..3u32 {
        let ring = |k: u32| {
            let a = k as f32 * TAU / STEPS as f32;
            let f = strand as f32;
            at(a, 0.300 + 0.012 * sin(a * 3.0 + t * 2.1 + f * 2.0) + 0.008 * sin(a * 7.0 - t * 3.3 + f), CORE)
        };
        for k in 0..STEPS {
            let p = [ring(k), ring(k + 1)];
            let k = 0.65 + 0.35 * sin(k as f32 * 0.47 + t * 2.7 + strand as f32 * 2.1);
            l.streak(p, 0.105, ORANGE, 0.40 * k);
            l.streak(p, 0.046, [1.0, 0.68, 0.16], 0.80 * k);
            l.streak(p, 0.014, WHITE, 0.60 * k * k);
        }
    }
    // Every stroke lives for a few moments, not all change at once.
    for k in 0..11u32 {
        let h = hash((tick + k * 2) / 4 * 101 + k * 131);
        let a = (k as f32 + unit(h)) * TAU / 11.0;
        let (mid, tip) = (at(a, 0.15, CORE), at(a + (unit(hash(h ^ 3)) - 0.5) * 0.5, 0.27 + 0.17 * unit(hash(h)), CORE));
        let bold = if k % 4 == 0 { 1.7 } else { 1.0 };
        l.bolt([[x, y, CORE], mid], 5, 0.016, 0.017 * bold, h);
        l.bolt([mid, tip], 6, 0.019, 0.012 * bold, hash(h));
        for fork in 0..3u32 {
            let g = hash(h ^ (fork * 77 + 11));
            let from = at(a, 0.11 + 0.05 * fork as f32, CORE);
            let turn = if (fork + k) % 2 == 0 { 0.5 } else { -0.5 };
            l.bolt([from, at(a + turn * (0.6 + 0.8 * unit(g)), 0.20 + 0.12 * unit(hash(g)), CORE)], 5, 0.015, 0.0075, g);
        }
    }
    // The star: rays and light, no body.
    let heart = [x, y, CORE];
    for k in 0..16u32 {
        let h = hash(tick / 2 * 17 + k * 59);
        let a = (k as f32 + unit(h)) * TAU / 16.0;
        l.streak([heart, at(a, 0.07 + 0.10 * unit(hash(h)), CORE)], 0.022, WHITE, 0.55);
    }
    for (size, c, k) in [(0.74, ORANGE, 0.34), (0.44, YELLOW, 0.58), (0.25, WHITE, 0.95), (0.15, [1.0, 0.98, 0.92], 1.0)] {
        // Flat in front of the wall, or that cuts a piece off.
        let face = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let face = (direction(&l.m, face.0), direction(&l.m, face.1));
        l.out.dot(face, point(&l.m, heart), size, [c[0], c[1], c[2], k * l.much]);
    }
}
