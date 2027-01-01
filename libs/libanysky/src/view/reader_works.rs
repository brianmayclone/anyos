//! What works behind the plate that is read: an open box with the same swung
//! brass, wheels on edge and springs as the cheeks, and in the middle three
//! glass cylinders with pistons. Two flasks feed them through tubes of glass.
//! Places are those of the sheet, which lies at depth 0.

use super::reader_body::*;
use super::reader_drive::{coil, wheel, Way};
use super::shape::*;
use super::skin::*;
use crate::math::*;

const AETHER: V3 = [0.34, 0.72, 1.0];
const AMBER: V3 = [1.0, 0.45, 0.10];
/// The three cylinders: middle, floor, height and radius.
const PUMPS: [f32; 3] = [-58.0, 0.0, 58.0];
const PUMP: [f32; 4] = [-128.0, -44.0, 164.0, 21.0];
/// How deep a piston goes and how far it moves.
const LOW: f32 = 12.0;
const TRAVEL: f32 = 82.0;
const FLASK: V3 = [195.0, 128.0, -52.0];
/// The pipe between the flasks and the tubes at the outer edge.
const PIPE: f32 = 190.0;
const EDGE: f32 = 269.0;
const RODS: [[f32; 2]; 2] = [[-100.0, -80.0], [8.0, -80.0]];

/// A ring and a collar where a pipe goes through something, along x.
fn collar(s: &mut Shape, [x, y, z]: V3, r: f32) {
    s.paint(OLD_BRASS).tube([x - 5.0, y, z], [x + 5.0, y, z], r, r, 14);
    s.paint(BRIGHT).tube([x - 7.0, y, z], [x + 7.0, y, z], r - 3.0, r - 3.0, 14);
}
fn glass(s: &mut Shape, from: V3, to: V3, r: f32) {
    s.paint([0.80, 0.92, 1.0, 3.07]).tube(from, to, r, r, 14);
}

/// The swung brass of the cheeks once more, between the bays.
fn rib(s: &mut Shape, x: f32) {
    let line = curve(&[[-216.0, -17.0], [-160.0, -20.0], [-95.0, -32.0], [-25.0, -52.0], [45.0, -50.0], [105.0, -32.0], [165.0, -20.0], [216.0, -17.0]], 4);
    let (a, b) = (x - 7.0, x + 7.0);
    s.paint(CAST).of(ROUGH);
    band(s, &line, [a + 2.0, b - 2.0], 0.0, 58.0);
    s.paint(OLD_BRASS);
    band(s, &line, [a, b], 3.0, 8.0);
    s.paint(BRIGHT);
    for side in [a, b - 2.0] {
        band(s, &line, [side, side + 2.0], 4.5, 0.0);
    }
    for i in (2..line.len() - 1).step_by(3) {
        let (p, q) = (line[i - 1], line[i + 1]);
        let n = normalize([0.0, p[1] - q[1], q[0] - p[0]]);
        s.paint(BRIGHT);
        rivet(s, [x, line[i][0] + n[1] * 3.0, line[i][1] + n[2] * 3.0], n, 3.8);
    }
}

/// Walls in small fields, so that the shadows of the works can lie on them.
fn walls(s: &mut Shape) {
    let line = curve(&[[-222.0, -52.0], [-165.0, -104.0], [-115.0, -146.0], [0.0, -146.0], [110.0, -146.0], [222.0, -146.0]], 3);
    const ACROSS: usize = 14;
    s.paint(DARK).of(ROUGH);
    for p in line.windows(2) {
        let n = normalize([0.0, p[0][1] - p[1][1], p[1][0] - p[0][0]]);
        for i in 0..ACROSS {
            let x = |i: usize| -306.0 + 612.0 * i as f32 / ACROSS as f32;
            s.quad_n([[x(i), p[0][0], p[0][1]], [x(i + 1), p[0][0], p[0][1]], [x(i + 1), p[1][0], p[1][1]], [x(i), p[1][0], p[1][1]]], [n; 4]);
        }
        for side in [-1.0, 1.0] {
            let (x, n) = (side * 306.0, [-side, 0.0, 0.0]);
            for k in 0..3 {
                let (f, g) = (k as f32 / 3.0, (k + 1) as f32 / 3.0);
                let q = [[x, p[0][0], p[0][1] * f], [x, p[1][0], p[1][1] * f], [x, p[1][0], p[1][1] * g], [x, p[0][0], p[0][1] * g]];
                s.quad_n(if side < 0.0 { q } else { [q[3], q[2], q[1], q[0]] }, [n; 4]);
            }
        }
    }
    s.block([0.0, 220.0, -73.0], [612.0, 3.0, 146.0]);
    s.paint(CAST).of(ROUGH).block([0.0, -224.0, -32.0], [612.0, 6.0, 60.0]);
    s.paint(MAHOGANY).of(PLANKS).block([0.0, -218.0, -32.0], [580.0, 9.0, 40.0]);
    s.paint(OLD_BRASS).block([0.0, -218.0, -10.0], [580.0, 10.0, 3.0]);
    // Straps with rivets on the back wall, half in the dark.
    for y in [-62.0, 62.0] {
        s.paint(CAST).of(ROUGH).block([0.0, y - 9.0, -144.0], [608.0, 18.0, 5.0]);
        for i in 0..13 {
            s.paint(OLD_BRASS);
            rivet(s, [(i as f32 - 6.0) * 46.0, y, -141.5], [0.0, 0.0, 1.0], 4.2);
        }
    }
}

/// A pipe of copper with bands of brass, like a small boiler.
fn vessel(s: &mut Shape, [half, y, z]: V3, r: f32) {
    s.within(mul(&moved([-half, y, z]), &turned(2, -PI * 0.5)), |s| {
        let l = half * 2.0;
        s.paint(RED_COPPER).lathe([0.0; 3], &[[0.0, 0.0], [1.0, r * 0.5], [5.0, r * 0.85], [11.0, r], [l - 11.0, r], [l - 5.0, r * 0.85], [l - 1.0, r * 0.5], [l, 0.0]], 20, true);
        for h in [10.0, l * 0.34, l * 0.66 - 6.0, l - 16.0] {
            s.paint(OLD_BRASS).lathe([0.0, h, 0.0], &[[0.0, r], [0.0, r + 2.6], [6.0, r + 2.6], [6.0, r]], 20, false);
            for i in 0..12 {
                let d = [cos(i as f32 * TAU / 12.0), 0.0, sin(i as f32 * TAU / 12.0)];
                s.paint(BRIGHT);
                rivet(s, add([0.0, h + 3.0, 0.0], scale(d, r + 2.6)), d, 1.9);
            }
        }
    });
}

fn middle(s: &mut Shape) {
    let [floor, z, high, r] = PUMP;
    vessel(s, [90.0, -178.0, z - 4.0], 21.0);
    vessel(s, [82.0, PIPE, FLASK[2]], 14.0);
    for x in PUMPS {
        // Neck, foot and head of a cylinder, and the glass between them.
        s.paint(OLD_BRASS).lathe([x, floor - 32.0, z], &[[0.0, 11.0], [14.0, 11.0], [16.0, r + 3.0], [20.0, r + 6.0], [29.0, r + 6.0], [32.0, r + 2.0], [36.0, r + 2.0], [36.0, r - 3.0], [33.0, 0.0]], 22, false);
        s.lathe([x, floor + high, z], &[[-4.0, r - 3.0], [-4.0, r + 2.0], [0.0, r + 2.0], [3.0, r + 6.0], [12.0, r + 6.0], [15.0, r + 1.0], [18.0, 12.0], [25.0, 11.0], [25.0, 5.0]], 22, false);
        for (y, n) in [(floor - 7.0, 8), (floor + high + 7.5, 8)] {
            for i in 0..n {
                let a = (i as f32 + 0.5) * TAU / n as f32;
                s.paint(BRIGHT);
                rivet(s, [x + cos(a) * (r + 6.0), y, z + sin(a) * (r + 6.0)], [cos(a), 0.0, sin(a)], 2.1);
            }
        }
        // Marks of the level on a strip behind the glass.
        s.paint(BRIGHT).block([x, floor + 6.0, z - r - 4.0], [7.0, high - 12.0, 2.0]);
        glass(s, [x, floor, z], [x, floor + high, z], r);
        // From the head up to the pipe, left and right of the piston's rod.
        for d in [-13.0, 13.0] {
            s.paint(BLUED).post([x + d, floor + high + 10.0, z - 8.0], PIPE - 12.0 - floor - high - 10.0, 2.2, 8);
        }
    }
    for x in [-87.0, -29.0, 29.0, 87.0] {
        s.paint(BLUED).post([x, floor - 10.0, z], high + 22.0, 2.6, 8);
        for y in [floor - 9.0, floor + high + 5.0] {
            s.paint(BRIGHT).post([x, y, z], 6.0, 5.0, 6);
        }
    }
}

/// Wheels' rods, a shelf with a flask on it, and tubes, left or right.
fn bay(s: &mut Shape, side: f32) {
    let mid = side * 184.0;
    s.paint(CAST).of(ROUGH).block([mid, 74.0, -62.0], [146.0, 8.0, 84.0]);
    s.paint(OLD_BRASS).block([mid, 72.5, -19.0], [146.0, 11.0, 3.5]);
    for i in 0..5 {
        s.paint(BRIGHT);
        rivet(s, [mid + (i as f32 - 2.0) * 30.0, 78.0, -17.2], [0.0, 0.0, 1.0], 2.8);
    }
    let [x, y, z] = [side * FLASK[0], FLASK[1], FLASK[2]];
    s.paint(OLD_BRASS).lathe([x, 82.0, z], &[[0.0, 28.0], [4.0, 28.0], [7.0, 20.0], [11.0, 18.0], [17.0, 23.0], [20.0, 23.0], [20.0, 14.0]], 20, false);
    s.paint(BRIGHT).ring([x, 100.0, z], 22.5, 1.5, 20);
    // What is in it shines. The glass stands a little off.
    let c = if side < 0.0 { AETHER } else { AMBER };
    let r = 31.0;
    let bowl: [[f32; 2]; 9] = core::array::from_fn(|i| { let a = -PI * 0.5 + i as f32 / 8.0 * 1.72; [sin(a) * r, cos(a) * r] });
    s.paint([c[0], c[1], c[2], 1.30]).of(PLAIN).lathe([x, y, z], &bowl, 20, true);
    s.paint([c[0], c[1], c[2], 1.55]).lathe([x, y, z], &[bowl[8], [bowl[8][0] + 0.5, 0.0]], 20, false);
    // A wire in the neck glows along.
    s.paint(BLUED).post([x, y - 6.0, z], 58.0, 1.4, 6);
    for i in 0..5 {
        s.paint([c[0], c[1], c[2], 1.9]).ring([x, y + 12.0 + i as f32 * 5.0, z], 5.0, 1.0, 10);
    }
    let mut round = [[0.0f32; 2]; 13];
    for (i, p) in round.iter_mut().enumerate().take(11) {
        let a = -PI * 0.5 + i as f32 / 10.0 * 2.78;
        *p = [sin(a) * 35.0, cos(a) * 35.0];
    }
    (round[11], round[12]) = ([40.0, 10.5], [52.0, 10.0]);
    s.paint([0.80, 0.92, 1.0, 3.07]).lathe([x, y, z], &round, 22, true);
    s.paint(OLD_BRASS).lathe([x, PIPE - 16.0, z], &[[0.0, 13.0], [0.0, 15.0], [5.0, 15.0], [7.0, 11.0], [16.0, 11.0]], 16, false);
    s.ball([x, PIPE, z], [13.0; 3], 16);
    // To the middle, and around the outer edge to the floor.
    glass(s, [side * 82.0, PIPE, z], [x - side * 10.0, PIPE, z], 8.0);
    glass(s, [x + side * 10.0, PIPE, z], [side * EDGE, PIPE, z], 8.0);
    glass(s, [side * EDGE, PIPE, z], [side * EDGE, -196.0, z], 8.0);
    s.paint(OLD_BRASS).ball([side * EDGE, PIPE, z], [12.5; 3], 16);
    for x in [86.0, 112.0, 177.0, 213.0, 252.0] {
        collar(s, [side * x, PIPE, z], 12.0);
    }
    for y in [170.0, 78.0, -46.0, -160.0] {
        s.paint(OLD_BRASS).post([side * EDGE, y, z], 9.0, 11.5, 14);
        s.paint(BRIGHT).post([side * EDGE, y + 2.5, z], 4.0, 12.6, 14);
    }
    s.paint(OLD_BRASS).lathe([side * EDGE, -209.0, z], &[[0.0, 17.0], [5.0, 17.0], [8.0, 12.0], [18.0, 11.0]], 14, false);
    s.paint([c[0], c[1], c[2], 1.55]).of(PLAIN).post([side * EDGE, -196.0, z], PIPE + 190.0, 1.6, 6);
}

/// Everything that stands still in there.
pub fn well(s: &mut Shape) {
    walls(s);
    for x in [-290.0, -100.0, 100.0, 290.0] {
        rib(s, x);
    }
    for [y, z] in RODS {
        s.paint(BLUED).tube([-300.0, y, z], [300.0, y, z], 8.0, 8.0, 12);
        for x in [-280.0, -113.0, -87.0, 87.0, 113.0, 280.0] {
            collar(s, [x, y, z], 15.0);
        }
    }
    middle(s);
    bay(s, -1.0);
    bay(s, 1.0);
}

pub fn movers(mut add: impl FnMut(Shape, M4, Way)) {
    let at = |p: V3| mul(&sheet(), &moved(p));
    for side in [-1.0f32, 1.0] {
        // Two pairs of wheels on edge that mesh, and a small one alone.
        for (x, rod, r, thick, teeth, paint, way) in [
            (134.0, 0, 54.0, 18.0, 24, OLD_BRASS, 1.0),
            (134.0, 1, 54.0, 18.0, 24, CAST, -1.0),
            (163.0, 0, 46.0, 15.0, 18, CAST, 1.0),
            (163.0, 1, 62.0, 15.0, 24, OLD_BRASS, -1.0),
            (204.0, 0, 36.0, 14.0, 16, RED_COPPER, 1.0),
        ] {
            let [y, z] = RODS[rod];
            add(wheel(r, thick, teeth, paint), mul(&at([side * x, y, z]), &turned(1, PI * 0.5)), Way::Turn(teeth as f32 * way * 0.5));
        }
        add(coil(262.0, 12.5, 19.0), at([side * 236.0, -204.0, -38.0]), Way::Bounce(2.0));
        add(coil(118.0, 11.0, 10.0), at([side * 204.0, -54.0, -38.0]), Way::Bounce(3.0));
    }
    // Behind the rods of the pistons, seen from the front.
    add(wheel(52.0, 10.0, 24, OLD_BRASS), at([-40.0, 98.0, -112.0]), Way::Turn(24.0));
    add(wheel(36.0, 10.0, 16, RED_COPPER), at([47.0, 112.0, -112.0]), Way::Turn(-16.0));
    let [floor, z, _, r] = PUMP;
    for (i, x) in PUMPS.into_iter().enumerate() {
        let phase = [0.12, 0.45, 0.78][i];
        let mut shape = Shape::new(Detail::BEST);
        shape.rolls = true;
        let s = &mut shape;
        s.paint(OLD_BRASS).lathe([0.0; 3], &[[0.0, 0.0], [0.0, r - 3.0], [5.0, r - 2.0], [5.0, r - 4.5], [8.0, r - 4.5], [8.0, r - 2.0], [15.0, r - 2.0], [17.0, r - 5.0], [17.0, 9.0], [24.0, 7.0], [24.0, 4.5]], 22, false);
        s.paint(BLUED).post([0.0, 20.0, 0.0], 148.0, 4.5, 10);
        s.paint(BRIGHT).post([0.0, 164.0, 0.0], 5.0, 11.0, 6);
        s.paint(RED_COPPER).ball([0.0, 174.0, 0.0], [8.0; 3], 14);
        add(shape, at([x, floor + 3.0, z]), Way::Piston(phase));
        let mut shape = Shape::new(Detail::BEST);
        shape.rolls = true;
        let c = if i == 1 { AMBER } else { AETHER };
        shape.paint([c[0], c[1], c[2], 1.28]).of(PLAIN).lathe([0.0; 3], &[[0.0, r - 3.2], [LOW + TRAVEL, r - 3.2]], 20, false);
        add(shape, at([x, floor + 2.0, z]), Way::Fill(phase));
    }
}

/// How high a piston stands, 0 to 1. Every plate takes it twice up and down.
fn stroke(phase: f32, turn: f32) -> f32 {
    0.5 - 0.5 * cos(TAU * (2.0 * turn + phase))
}
pub fn piston(phase: f32, turn: f32) -> M4 {
    moved([0.0, LOW + TRAVEL * stroke(phase, turn), 0.0])
}
pub fn fill(phase: f32, turn: f32) -> M4 {
    sized([1.0, (LOW + TRAVEL * stroke(phase, turn)) / (LOW + TRAVEL), 1.0])
}

/// Lights in the glass: place in the workshop, half size, colour and strength.
pub fn lights(turn: f32, clock: f32, mut spot: impl FnMut(V3, [f32; 2], V3, f32)) {
    let at = |p: V3| point(&sheet(), p);
    let flicker = 0.92 + 0.08 * sin(clock * 19.0) * sin(clock * 6.3);
    let [floor, z, _, r] = PUMP;
    for (i, x) in PUMPS.into_iter().enumerate() {
        let c = if i == 1 { AMBER } else { AETHER };
        let high = LOW + TRAVEL * stroke([0.12, 0.45, 0.78][i], turn);
        spot(at([x, floor + high * 0.5, z + r]), [40.0, 26.0 + high * 0.6], c, 0.42 * flicker);
        // Bubbles rise up to the piston.
        for b in 0..5u32 {
            let l = unit(hash(b * 3 + i as u32 * 31 + 900));
            let t = fract(l + clock * (0.7 + 0.6 * l));
            spot(at([x + (l - 0.5) * 22.0, floor + 4.0 + (high - 6.0) * t, z + r - 1.0]), [2.6; 2], [0.9, 0.96, 1.0], 0.8 * sin(PI * t));
        }
    }
    for side in [-1.0f32, 1.0] {
        let c = if side < 0.0 { AETHER } else { AMBER };
        let [x, y, z] = FLASK;
        spot(at([side * x, y - 6.0, z + 34.0]), [66.0, 62.0], c, 0.50 * flicker);
        for b in 0..6u32 {
            let l = unit(hash(b * 5 + 700));
            let t = fract(l + clock * (0.5 + 0.5 * l));
            spot(at([side * x + (unit(hash(b + 50)) - 0.5) * 34.0, y - 24.0 + 26.0 * t, z + 32.0]), [2.4; 2], [0.9, 0.96, 1.0], 0.8 * sin(PI * t));
        }
        // Sparks run from the floor around the edge into the middle.
        let (up, over) = (PIPE + 196.0, EDGE - 82.0);
        for n in 0..7 {
            let way = fract(n as f32 / 7.0 + clock * 0.35 + turn.abs() * 2.0) * (up + over);
            let p = if way < up { [side * EDGE, way - 196.0, z + 9.0] } else { [side * (EDGE - (way - up)), PIPE, z + 9.0] };
            let long = if way < up { [9.0, 24.0] } else { [24.0, 9.0] };
            spot(at(p), long, c, 0.95);
        }
    }
}
