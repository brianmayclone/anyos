//! What moves in the newspaper machine. Every part is built once around its
//! own middle and only its place changes, so turning costs no new triangles.

use alloc::vec::Vec;

use super::reader_body::*;
use super::shape::*;
use super::skin::*;
use crate::math::*;

#[derive(Clone, Copy)]
pub enum Way {
    /// Turns around its own z axis, so many teeth of 24 for a plate.
    Turn(f32),
    Crank,
    Needle,
    /// Gets shorter along y while a plate is on its way.
    Spring,
}
pub struct Mover {
    pub shape: Shape,
    pub at: M4,
    pub way: Way,
}

impl Way {
    /// `turn` counts plates, `press` is 1 in the middle of a stroke.
    pub fn pose(self, turn: f32, press: f32, clock: f32) -> M4 {
        match self {
            // Three bars make six spokes, so every wheel ends as it began.
            Way::Turn(teeth) => turned(2, turn * TAU * 24.0 / teeth),
            Way::Crank => turned(2, -turn * TAU),
            Way::Needle => turned(2, 0.9 - 1.9 * press + 0.02 * sin(clock * 9.0) + 0.03 * sin(clock * 1.7)),
            Way::Spring => sized([1.0, 1.0 - 0.16 * press, 1.0]),
        }
    }
}

/// A toothed wheel with a turned rim, a hub and bolts.
fn wheel(r: f32, thick: f32, teeth: usize, paint: Paint) -> Shape {
    let mut shape = Shape::new(Detail::BEST);
    shape.rolls = true;
    let s = &mut shape;
    s.paint(paint).gear(r, thick, teeth);
    let h = thick * 0.5;
    for side in [-1.0, 1.0] {
        s.within(turned(0, side * PI * 0.5), |s| {
            s.paint(paint).lathe([0.0; 3], &[[h, r * 0.80], [h + 1.8, r * 0.785], [h + 1.8, r * 0.70], [h, r * 0.685]], teeth.min(28), false);
            s.paint(BRIGHT).lathe([0.0; 3], &[[h * 1.6, r * 0.2], [h * 1.6 + 2.0, r * 0.17], [h * 1.6 + 2.0, r * 0.10], [h * 1.6 + 5.0, r * 0.09], [h * 1.6 + 5.0, 0.0]], 12, false);
            for i in 0..6 {
                let a = (i as f32 + 0.5) * TAU / 6.0;
                s.paint(BRIGHT);
                rivet(s, [cos(a) * r * 0.74, h + 1.8, sin(a) * r * 0.74], [0.0, 1.0, 0.0], (r * 0.045).clamp(1.6, 4.0));
            }
        });
    }
    shape
}

fn coil(high: f32, r: f32, turns: f32) -> Shape {
    let mut shape = Shape::new(Detail { fine: false, dot: 0.0 });
    shape.rolls = true;
    let s = &mut shape;
    s.paint(BLUED).post([0.0; 3], high, r * 0.42, 10);
    let n = (turns * 12.0) as usize;
    let ring = |i: usize| -> [(V3, V3); 6] {
        let f = i as f32 / n as f32;
        let a = f * TAU * turns;
        let out = [cos(a), 0.0, sin(a)];
        core::array::from_fn(|j| {
            let b = TAU * j as f32 / 6.0;
            let d = add(scale(out, cos(b)), [0.0, sin(b), 0.0]);
            (add(add([0.0, high * (0.04 + 0.92 * f), 0.0], scale(out, r)), scale(d, r * 0.20)), d)
        })
    };
    s.paint([0.62, 0.50, 0.36, 0.92]);
    let mut a = ring(0);
    for i in 1..=n {
        let b = ring(i);
        for j in 0..6 {
            let k = (j + 1) % 6;
            s.quad_n([a[j].0, a[k].0, b[k].0, b[j].0], [a[j].1, a[k].1, b[k].1, b[j].1]);
        }
        a = b;
    }
    for y in [-3.0, high - 3.0] {
        s.paint(OLD_BRASS).post([0.0, y, 0.0], 6.0, r * 1.25, 14);
    }
    shape
}

fn crank() -> Shape {
    let mut shape = Shape::new(Detail::BEST);
    shape.rolls = true;
    let s = &mut shape;
    // Built around z, which will point to the right.
    s.paint(BLUED).tube([0.0, 0.0, -10.0], [0.0, 0.0, 34.0], 13.0, 13.0, 16);
    s.within(turned(0, PI * 0.5), |s| {
        s.paint(OLD_BRASS).lathe([0.0; 3], &[[8.0, 25.0], [30.0, 25.0], [33.0, 21.0], [33.0, 11.0], [38.0, 10.0], [38.0, 0.0]], 20, false);
    });
    // The arm gets thinner outwards and is bent a little.
    let arm = [[0.0, 0.0, 20.0, 17.0], [44.0, 7.0, 21.0, 13.0], [88.0, 8.0, 25.0, 11.5], [132.0, 0.0, 30.0, 13.0]];
    for w in arm.windows(2) {
        let ([x, y, z, a], [u, v, q, b]) = (w[0], w[1]);
        let d = normalize([u - x, v - y, 0.0]);
        let n = [-d[1], d[0], 0.0];
        let at = |p: V3, r: f32, up: f32| add(add(p, scale(n, r)), [0.0, 0.0, up]);
        let (p, o) = ([x, y, z], [u, v, q]);
        s.paint(OLD_BRASS);
        s.quad([at(p, -a, 6.0), at(o, -b, 6.0), at(o, b, 6.0), at(p, a, 6.0)]);
        s.quad([at(p, a, -6.0), at(o, b, -6.0), at(o, -b, -6.0), at(p, -a, -6.0)]);
        s.quad([at(p, a, 6.0), at(o, b, 6.0), at(o, b, -6.0), at(p, a, -6.0)]);
        s.quad([at(p, -a, -6.0), at(o, -b, -6.0), at(o, -b, 6.0), at(p, -a, 6.0)]);
    }
    s.within(mul(&moved([132.0, 0.0, 20.0]), &turned(0, PI * 0.5)), |s| {
        s.paint(OLD_BRASS).lathe([0.0; 3], &[[0.0, 0.0], [0.0, 18.0], [3.0, 20.0], [19.0, 20.0], [22.0, 17.0], [22.0, 11.0], [30.0, 11.0], [32.0, 15.0], [37.0, 15.0], [39.0, 11.0]], 18, false);
        s.paint(MAHOGANY).of(PLANKS).lathe([0.0; 3], &[[38.0, 11.0], [46.0, 13.0], [66.0, 18.5], [90.0, 21.0], [112.0, 20.0], [128.0, 15.5], [134.0, 13.0]], 18, true);
        s.paint(OLD_BRASS).lathe([0.0; 3], &[[133.0, 14.0], [136.0, 15.5], [141.0, 14.0], [144.0, 8.0], [145.0, 0.0]], 16, true);
    });
    shape
}

pub fn movers() -> Vec<Mover> {
    let mut all = Vec::new();
    let mut add = |shape, at, way| all.push(Mover { shape, at, way });
    for side in [-1.0f32, 1.0] {
        // The train behind the swung cheeks: wheels that stand on edge.
        for (x, y, z, r, thick, teeth, paint, way) in [
            (388.0, 112.0, 168.0, 56.0, 20.0, 24.0, OLD_BRASS, 1.0),
            (428.0, 112.0, 168.0, 48.0, 18.0, 24.0, CAST, 1.0),
            (388.0, 206.0, 52.0, 58.0, 18.0, 24.0, CAST, -1.0),
            (452.0, 206.0, 52.0, 50.0, 17.0, 24.0, OLD_BRASS, -1.0),
            (420.0, 286.0, 20.0, 36.0, 16.0, 16.0, RED_COPPER, 1.0),
            (462.0, 150.0, -60.0, 62.0, 16.0, 36.0, OLD_BRASS, 1.0),
        ] {
            add(wheel(r, thick, teeth as usize, paint), sideways([side * x, y, z]), Way::Turn(teeth * way));
        }
        let lean = mul(&moved([side * 466.0, 84.0, 196.0]), &mul(&turned(0, -0.72), &turned(2, side * 0.05)));
        add(coil(168.0, 15.0, 12.0), lean, Way::Spring);
        let lean = mul(&moved([side * 424.0, 176.0, 118.0]), &turned(0, -0.42));
        add(coil(118.0, 11.0, 11.0), lean, Way::Spring);
    }
    // The large wheel beside the plates.
    add(wheel(214.0, 26.0, 48, CAST), sideways([326.0, 372.0, -286.0]), Way::Turn(48.0));
    add(wheel(190.0, 20.0, 48, OLD_BRASS), sideways([-322.0, 356.0, -286.0]), Way::Turn(48.0));
    // Three wheels outside at the right.
    add(wheel(74.0, 15.0, 24, OLD_BRASS), sideways([532.0, 364.0, 4.0]), Way::Turn(-24.0));
    add(wheel(62.0, 13.0, 18, OLD_BRASS), sideways([534.0, 452.0, -88.0]), Way::Turn(18.0));
    add(wheel(46.0, 13.0, 16, RED_COPPER), sideways([534.0, 356.0, -112.0]), Way::Turn(16.0));
    add(crank(), mul(&sideways(CRANK), &turned(2, 2.1)), Way::Crank);
    let mut needle = Shape::new(Detail { fine: false, dot: 0.0 });
    needle.rolls = true;
    needle.paint([0.10, 0.07, 0.06, 0.1]).taper([0.0, -9.0, 4.2], [4.2, 41.0, 1.4], 0.15);
    needle.paint(OLD_BRASS).tube([0.0, 0.0, 3.0], [0.0, 0.0, 7.0], 4.6, 3.4, 12);
    add(needle, dial(), Way::Needle);
    all
}

/// Plates in the magazine. They rise behind the frame and sink at the back.
pub const CARDS: usize = 15;
/// Where the head of a plate is, `n` counts from the front and may lie between two.
pub fn card_at(n: f32) -> M4 {
    let u = (n / CARDS as f32).clamp(0.0, 1.05);
    let a = u * PI * 0.60;
    let (y, z) = (462.0 + 128.0 * sin(a), -112.0 - 262.0 * (1.0 - cos(a)) * 0.95 - 40.0 * u);
    mul(&mul(&moved([0.0, y, z]), &turned(0, -LEAN - 0.55 * u)), &sized([1.0 - 0.035 * u, 1.0, 1.0]))
}

/// How the plate that is read stands on its hinge above the frame.
pub fn hinge(elapsed: f32) -> M4 {
    // Up against its weight, down on its own, and a short bounce.
    let lift = if elapsed < 0.20 {
        smooth(0.0, 0.20, elapsed)
    } else if elapsed < 0.50 {
        let t = (elapsed - 0.20) / 0.30;
        1.0 - t * t
    } else if elapsed < 0.64 {
        let t = (elapsed - 0.50) / 0.14;
        0.055 * 4.0 * t * (1.0 - t)
    } else {
        0.0
    };
    let top = SHEET[1] * 0.5 + 4.0;
    mul(&moved([0.0, top, 0.0]), &mul(&turned(0, -lift * 1.9), &moved([0.0, -top, 0.0])))
}
