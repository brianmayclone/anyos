//! The hover core that holds the island up: a riveted ball with four large
//! portholes on a stepped foot, a head with springs above it, glass tubes full
//! of plasma and thick copper pipes along its sides. What burns and turns
//! inside is in `pulse`.

mod pulse;

pub(super) use pulse::{moving, shine};

use super::shape::*;
use super::skin::*;
use super::tanks::{dial, PANE};
use crate::math::*;

/// The middle of the ball and its radius.
const MID: f32 = 1.95;
const R: f32 = 1.12;
/// How far the portholes look up, and the angle from their middle to their
/// edge. At 40 degrees neighbours touch.
const LIFT: f32 = 0.454;
const HOLE: f32 = 0.611;
/// The wall ends here, below at the foot and above at the head.
const ENDS: [f32; 2] = [-0.80, 0.86];
/// Where the pipes stand.
const PIPES: f32 = 1.33;

const CAST: Paint = [0.30, 0.285, 0.28, 0.72];
/// The plates of the ball, warmer than the foot.
const SHELL: Paint = [0.50, 0.415, 0.33, 0.78];
const DARK: Paint = [0.20, 0.19, 0.19, 0.55];
const GOLD: Paint = [0.78, 0.60, 0.33, 0.96];
const RED: Paint = [0.60, 0.12, 0.08, 0.45];
const BLUE: V3 = [0.36, 0.72, 1.0];
const AMBER: V3 = [1.0, 0.55, 0.16];

fn lit(c: V3, much: f32) -> Paint {
    [c[0], c[1], c[2], much]
}

/// A quarter of a turn for each of the four sides, x points outwards.
fn side(k: usize) -> M4 {
    turned(1, k as f32 * PI / 2.0)
}
/// The same for the four corners, between the sides.
fn corner(k: usize) -> M4 {
    turned(1, PI / 4.0 + k as f32 * PI / 2.0)
}
/// In the middle of the ball with y out of a porthole.
fn porthole(k: usize) -> M4 {
    mul(&mul(&moved([0.0, MID, 0.0]), &corner(k)), &turned(2, LIFT - PI / 2.0))
}

/// The way of a glass tube beside the ball, from its foot at 0 to the head.
fn arc(k: f32) -> V3 {
    let a = k * 1.42;
    [0.50 + (PIPES - 0.50) * cos(a), 2.16 + 1.06 * sin(a), 0.0]
}

pub(super) fn model(s: &mut Shape) {
    foot(s);
    for k in 0..4 {
        s.within(mul(&moved([0.0, MID, 0.0]), &corner(k)), wall);
        s.within(porthole(k), rim);
        s.within(side(k), |s| pipes(s, k));
        s.within(corner(k), boiler);
    }
    // Belts around the ball, below the portholes.
    for (y, r) in [(-0.43, 1.035), (-0.66, 0.91)] {
        s.paint(BRASS).ring([0.0, MID + y, 0.0], r, 0.026, 32);
        s.paint(GOLD).rivets([0.0, MID + y - 0.075, 0.0], r - 0.035, 0.036, 32);
    }
    head(s);
    s.within(turned(1, 0.40), plate);
    // The body of the fire and the glass around it, seen best at its edge.
    s.paint([1.0, 0.42, 0.08, 3.38]).of(PLAIN).ball([0.0, MID, 0.0], [0.34; 3], 20);
    s.paint([0.45, 0.72, 1.0, 3.06]).of(PLAIN).ball([0.0, MID, 0.0], [0.47; 3], 20);
}

fn foot(s: &mut Shape) {
    s.paint(CAST).of(PLATE).lathe([0.0, 0.1, 0.0], &[[0.0, 1.38], [0.08, 1.38], [0.10, 1.35], [0.10, 1.20], [0.20, 1.18], [0.20, 1.0]], 32, false);
    s.paint(BRASS).ring([0.0, 0.20, 0.0], 1.25, 0.022, 32).ring([0.0, 0.31, 0.0], 1.10, 0.030, 32);
    s.rivets([0.0, 0.205, 0.0], 1.31, 0.045, 32);
    s.paint(DARK).of(PLATE).lathe([0.0; 3], &[[0.30, 1.0], [0.66, 1.0]], 32, false);
    s.paint(BRASS).lathe([0.0; 3], &[[0.62, 1.0], [0.62, 1.05], [0.67, 1.06], [0.72, 1.03], [0.72, 0.96]], 32, false);
    s.paint(CAST).of(PLATE).lathe([0.0; 3], &[[0.72, 0.97], [0.80, 0.90], [0.90, 0.80], [0.96, 0.76]], 32, true);
    s.paint(BRASS).lathe([0.0; 3], &[[0.95, 0.76], [0.95, 0.84], [1.02, 0.85], [1.08, 0.80], [1.08, 0.66]], 32, false);
    s.rivets([0.0, 1.06, 0.0], 0.80, 0.035, 24);
    for k in 0..16 {
        s.within(turned(1, (k as f32 + 0.5) * TAU / 16.0), |s| {
            if k == 0 {
                // Here hangs the plate.
            } else if k % 2 == 0 {
                // The fire below is seen through little windows.
                s.within(mul(&moved([1.0, 0.47, 0.0]), &turned(2, -PI / 2.0)), |s| {
                    s.paint(BRASS).lathe([0.0; 3], &[[0.0, 0.105], [0.03, 0.10], [0.03, 0.07], [0.0, 0.07]], 12, false);
                    s.paint(lit(AMBER, 1.72)).tube([0.0, -0.02, 0.0], [0.0, 0.012, 0.0], 0.075, 0.075, 12);
                });
            } else {
                s.paint(CAST).block([1.0, 0.30, 0.0], [0.09, 0.33, 0.13]);
                s.paint(BRASS).block([1.045, 0.34, 0.0], [0.02, 0.24, 0.05]);
            }
        });
    }
    // Inside: a stair of rings up to the plate the beam comes from.
    s.paint(DARK).of(PLATE).lathe([0.0; 3], &[[1.06, 0.72], [1.06, 0.50], [1.12, 0.48], [1.12, 0.38], [1.17, 0.36], [1.17, 0.0]], 24, false);
    s.paint(GOLD).ring([0.0, 1.12, 0.0], 0.46, 0.022, 24).ring([0.0, 1.17, 0.0], 0.33, 0.024, 24);
    s.paint(lit(BLUE, 1.80)).post([0.0, 1.16, 0.0], 0.03, 0.28, 20);
    s.paint(GOLD).post([0.0, 1.16, 0.0], 0.06, 0.07, 10);
}

/// A quarter of the ball with a hole in it, x in its middle.
fn wall(s: &mut Shape) {
    let (c, e) = (cos(LIFT), sin(LIFT));
    let (rays, rows) = if s.dot > 0.04 { (16, 1) } else if s.far() { (24, 2) } else { (48, 3) };
    let way = |i: usize, a: f32| -> V3 {
        let [x, z] = { let f = i as f32 * TAU / rays as f32; [cos(f), sin(f)] };
        add(scale([c, e, 0.0], cos(a)), scale([-e * x, c * x, z], sin(a)))
    };
    let inside = |d: V3| d[0] > 0.0 && d[2].abs() <= d[0] && d[1] >= ENDS[0] && d[1] <= ENDS[1];
    // From the hole outwards until the next quarter begins.
    let ends: [f32; 49] = core::array::from_fn(|i| {
        let (mut a, mut step) = (HOLE, 0.1);
        for _ in 0..40 {
            if inside(way(i % rays, a + step)) { a += step } else { step *= 0.5 }
        }
        a
    });
    let k = 1.0 / SIZES[PLATE as usize];
    for (r, sign, paint) in [(R, 1.0, SHELL), (R - 0.06, -1.0, DARK)] {
        s.paint(paint).of(PLATE);
        for i in 0..rays {
            for j in 0..rows {
                let at = |i: usize, j: usize| way(i % rays, mix(HOLE, ends[i % rays], j as f32 / rows as f32));
                let mut q = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)];
                if sign > 0.0 {
                    q.reverse();
                }
                for n in [0, 1, 2, 0, 2, 3] {
                    let d = q[n];
                    let round = atan2(d[2], d[0]);
                    s.corner(scale(d, r), scale(d, sign), [round * r * k, d[1] * 1.2 * r * k], [-sin(round), 0.0, cos(round)]);
                }
            }
        }
    }
}

/// The wide engraved ring around a porthole.
fn rim(s: &mut Shape) {
    s.paint(GOLD).lathe([0.0; 3], &[[0.84, 0.735], [0.895, 0.748], [0.948, 0.708], [0.930, 0.692], [0.975, 0.645], [1.005, 0.635], [1.01, 0.60], [0.98, 0.585], [0.90, 0.585], [0.84, 0.62], [0.84, 0.735]], 36, false);
    s.paint(BRASS).rivets([0.0, 0.935, 0.0], 0.725, 0.034, 24);
    if s.far() || !s.fine {
        return;
    }
    // Lines as on a compass.
    s.paint([0.17, 0.12, 0.07, 0.3]).of(PLAIN);
    for k in 0..48 {
        s.within(mul(&turned(1, k as f32 * TAU / 48.0), &mul(&moved([0.675, 0.951, 0.0]), &turned(2, -0.64))), |s| {
            let long = if k % 4 == 0 { 0.062 } else { 0.034 };
            s.block([0.0, 0.0, 0.0], [long, 0.006, if k % 4 == 0 { 0.014 } else { 0.008 }]);
        });
    }
}

/// On each of the four sides: a copper pipe out of the ground, a stub into
/// the ball, and the glass tube up to the head.
fn pipes(s: &mut Shape, k: usize) {
    let flange = |s: &mut Shape, at: V3, along: V3, r: f32| {
        let d = scale(along, 0.028);
        s.paint(BRASS).tube(sub(at, d), add(at, d), r, r, 14);
    };
    let up = [0.0, 1.0, 0.0];
    s.paint(COPPER).tube([PIPES, 0.18, 0.0], [PIPES, 2.02, 0.0], 0.095, 0.095, 12);
    for y in [0.22, 0.72, 1.42, 1.72] {
        flange(s, [PIPES, y, 0.0], up, 0.135);
    }
    s.paint(COPPER).tube([0.98, MID - 0.10, 0.0], [PIPES, MID - 0.10, 0.0], 0.115, 0.115, 12);
    s.ball([PIPES, MID - 0.10, 0.0], [0.13; 3], 12);
    flange(s, [1.13, MID - 0.10, 0.0], [1.0, 0.0, 0.0], 0.17);
    // Clamps hold it to the foot and the ball.
    s.paint(CAST).block([1.14, 0.52, 0.0], [0.34, 0.07, 0.10]).block([1.15, 1.54, 0.0], [0.30, 0.06, 0.09]);
    // The glass and what glows in it, blue and orange by turns.
    let n = if s.far() { 6 } else { 12 };
    let colors = if k % 2 == 0 { [[0.20, 0.56, 1.0], [0.52, 0.42, 1.0]] } else { [[1.0, 0.56, 0.12], [1.0, 0.30, 0.08]] };
    for i in 0..n {
        let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        s.paint(lit(mix3(colors[0], colors[1], a), 1.69)).tube(arc(a), arc(b), 0.034, 0.034, 6);
    }
    for i in 0..n {
        let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        s.paint(PANE).of(PLAIN).tube(arc(a), arc(b), 0.078, 0.078, 10);
    }
    for (a, r) in [(0.0, 0.125), (0.5, 0.098), (1.0, 0.125)] {
        let along = normalize(sub(arc(a + 0.02), arc(a - 0.02)));
        flange(s, arc(a), along, r);
    }
    // To be read and turned from outside.
    s.within(mul(&moved([PIPES + 0.10, 0.98, 0.0]), &turned(1, PI / 2.0)), |s| dial(s, [0.0; 3], 0.105));
    s.within(mul(&moved([PIPES + 0.15, 0.50, 0.0]), &turned(1, PI / 2.0)), |s| {
        s.paint(IRON).tube([0.0, 0.0, -0.10], [0.0; 3], 0.022, 0.022, 6);
        s.paint(RED).wheel(0.11, 0.028, 5);
    });
}

/// A little boiler at each corner.
fn boiler(s: &mut Shape) {
    let x = 1.66;
    s.paint(CAST).lathe([x, 0.1, 0.0], &[[0.0, 0.25], [0.07, 0.25], [0.08, 0.20]], 16, false);
    s.paint(COPPER).lathe([x, 0.16, 0.0], &[[0.0, 0.19], [0.42, 0.19]], 16, false);
    s.paint(BRASS).dome([x, 0.58, 0.0], [0.19, 0.13, 0.19], 16);
    for y in [0.24, 0.40, 0.57] {
        s.ring([x, y, 0.0], 0.192, 0.016, 16);
    }
    s.post([x, 0.70, 0.0], 0.07, 0.035, 8).ball([x, 0.80, 0.0], [0.045; 3], 8);
    super::tanks::pipe(s, &[[x - 0.10, 0.66, 0.0], [x - 0.10, 0.84, 0.0], [x - 0.52, 0.84, 0.0], [x - 0.80, 0.84, 0.0]], 0.036);
    s.within(mul(&moved([x + 0.19, 0.48, 0.0]), &turned(1, PI / 2.0)), |s| dial(s, [0.0; 3], 0.07));
}

fn head(s: &mut Shape) {
    // Inside, a cone down to the second plate.
    s.paint(DARK).of(PLATE).lathe([0.0; 3], &[[2.68, 0.16], [2.68, 0.22], [2.80, 0.30], [2.90, 0.58]], 20, false);
    s.paint(lit(BLUE, 1.80)).lathe([0.0; 3], &[[2.675, 0.0], [2.675, 0.18]], 16, false);
    s.paint(GOLD).ring([0.0, 2.68, 0.0], 0.20, 0.022, 20);
    s.paint(BRASS).lathe([0.0; 3], &[[2.86, 0.55], [2.86, 0.66], [2.93, 0.67], [2.98, 0.60], [2.98, 0.50]], 28, false).rivets([0.0, 2.965, 0.0], 0.63, 0.034, 20);
    s.paint(CAST).of(PLATE).lathe([0.0; 3], &[[2.96, 0.52], [3.10, 0.48], [3.10, 0.66], [3.14, 0.69], [3.26, 0.69], [3.30, 0.66], [3.30, 0.0]], 28, false);
    s.paint(GOLD).ring([0.0, 3.20, 0.0], 0.69, 0.024, 28).rivets([0.0, 3.31, 0.0], 0.60, 0.045, 16);
    // The head rides on springs, or every beat would shake the island.
    s.paint(STEEL).post([0.0, 3.30, 0.0], 0.40, 0.16, 14);
    s.paint(lit(BLUE, 1.75)).lathe([0.0; 3], &[[3.42, 0.17], [3.52, 0.17]], 14, false);
    for k in 0..4 {
        s.within(corner(k), |s| {
            s.paint(IRON).post([0.40, 3.30, 0.0], 0.38, 0.035, 8);
            s.paint(GOLD);
            if s.far() && !s.fine {
                s.post([0.40, 3.34, 0.0], 0.28, 0.08, 6);
                return;
            }
            for i in 0..if s.far() { 4 } else { 7 } {
                let y = 3.34 + i as f32 * if s.far() { 0.09 } else { 0.048 };
                s.within(mul(&moved([0.40, y, 0.0]), &turned(0, 0.12)), |s| { s.ring([0.0; 3], 0.085, 0.017, 12); });
            }
        });
        s.within(side(k), |s| { s.paint(COPPER).tube([0.46, 3.28, 0.0], [0.38, 3.70, 0.0], 0.04, 0.04, 8); });
    }
    s.paint(BRASS).lathe([0.0; 3], &[[3.66, 0.30], [3.66, 0.54], [3.69, 0.56], [3.75, 0.56], [3.78, 0.53], [3.78, 0.40]], 28, false).rivets([0.0, 3.785, 0.0], 0.48, 0.036, 16);
    s.paint(COPPER).dome([0.0, 3.77, 0.0], [0.41, 0.20, 0.41], 20);
    s.paint(BRASS).lathe([0.0; 3], &[[3.95, 0.14], [4.0, 0.14], [4.02, 0.07], [4.14, 0.05], [4.15, 0.09], [4.18, 0.09], [4.18, 0.0]], 14, false);
    s.paint(lit(BLUE, 1.90)).ball([0.0, 4.25, 0.0], [0.075; 3], 12);
    // Safety valves, see `VENTS`.
    for x in [-0.30, 0.30] {
        s.paint(BRASS).post([x, 3.84, 0.0], 0.16, 0.035, 8).lathe([x, 3.98, 0.0], &[[0.0, 0.035], [0.05, 0.06]], 8, false);
    }
}

pub(super) const VENTS: &[(V3, bool)] = &[([-0.30, 4.02, 0.0], false), ([0.30, 4.02, 0.0], false)];

/// »Ich halte.«, scratched by hand: strokes from and to, in tenths of a letter.
const SCRATCHED: [&[[i8; 4]]; 9] = [
    &[[0, 0, 1, 10]],
    &[[6, 6, 2, 6], [2, 6, 0, 3], [0, 3, 2, 0], [2, 0, 6, 1]],
    &[[0, 0, 1, 10], [1, 5, 5, 6], [5, 6, 5, 0]],
    &[],
    &[[0, 0, 1, 10], [1, 5, 5, 6], [5, 6, 5, 0]],
    &[[5, 6, 1, 6], [1, 6, 0, 1], [0, 1, 4, 1], [5, 6, 6, 0]],
    &[[1, 10, 0, 0]],
    &[[2, 9, 2, 0], [2, 0, 5, 0], [0, 6, 5, 7]],
    &[[0, 3, 5, 4], [5, 4, 4, 6], [4, 6, 1, 6], [1, 6, 0, 2], [0, 2, 5, 0]],
];

/// The plate on its foot with the words somebody left there. x points out.
fn plate(s: &mut Shape) {
    s.within(mul(&moved([1.06, 0.30, 0.0]), &turned(1, PI / 2.0)), |s| {
        s.paint(BRASS).block([0.0, 0.03, 0.0], [0.56, 0.20, 0.03]);
        if s.dot > 0.013 {
            return;
        }
        s.paint(COAL).of(PLAIN);
        let mut x = -0.245;
        for letter in SCRATCHED {
            let mut wide = 3;
            for &[a, b, c, d] in letter {
                let at = |x0: i8, y: i8| [x + f32::from(x0) * 0.0085, 0.085 + f32::from(y) * 0.0095, 0.016];
                s.tube(at(a, b), at(c, d), 0.0042, 0.0028, 4);
                wide = wide.max(a).max(c);
            }
            x += f32::from(wide) * 0.0085 + 0.016;
        }
        s.ball([x, 0.088, 0.016], [0.006; 3], 5);
    });
}
