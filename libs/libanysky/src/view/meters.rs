//! The instruments of the bar above, one of a kind for each number: a
//! manometer on its steam pipe, a glowing voltmeter between insulators, a
//! balance hanging in chains and a thermometer with cooling fins. Cases and
//! faces are painted once, needle, lamp and glow are drawn in every picture.
//! The small dials of windows and the knob below them are of the same make.

use super::dress::{Part, PAGE};
use super::letters::DOT;
use super::plates::{Area, Color, Plates};
use super::vessel::{metal, over};
use crate::math::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Meter {
    Steam, Power, Load, Heat,
    /// The small one of the windows. A full swing is nothing bad there, so
    /// its scale has no red part.
    Plain,
}
use Meter::*;

/// Size of the drawing. All numbers below are places in it.
pub const SIZE: [f32; 2] = [54.0, 46.0];
const MID: [f32; 2] = [27.0, 23.0];
/// The case without what is mounted beside it, and the face in it.
pub const CASE: f32 = 20.0;
const FACE: f32 = 15.6;
/// Where the red part of the scale begins: all that is made is used.
pub const FULL: f32 = 0.8;
const LAMP: [f32; 2] = [47.4, 6.6];

const BRASS: V3 = [0.76, 0.56, 0.28];
const COPPER: V3 = [0.80, 0.42, 0.25];
const IRON: V3 = [0.36, 0.34, 0.33];
const STEEL: V3 = [0.60, 0.61, 0.62];
const VERDIGRIS: V3 = [0.22, 0.46, 0.38];

impl Meter {
    fn part(self) -> Part {
        match self {
            Steam => Part::Steam,
            Power => Part::Power,
            Load => Part::Load,
            Heat => Part::Heat,
            Plain => Part::Dial,
        }
    }
    fn dark(self) -> bool {
        self == Power
    }
}

fn far(p: [f32; 2], m: [f32; 2]) -> f32 {
    let d = [p[0] - m[0], p[1] - m[1]];
    sqrt(d[0] * d[0] + d[1] * d[1])
}
/// A half ball or the head of a screw.
fn knob(p: [f32; 2], m: [f32; 2], r: f32, color: V3) -> Option<[f32; 4]> {
    let d = [(p[0] - m[0]) / r, (p[1] - m[1]) / r];
    let q = d[0] * d[0] + d[1] * d[1];
    (q < 1.0).then(|| metal([d[0], d[1], sqrt(1.0 - q) + 0.25], color, 0.9))
}
/// A bent wire of thickness `t` along a circle.
fn hoop(p: [f32; 2], m: [f32; 2], r: f32, t: f32, color: V3) -> Option<[f32; 4]> {
    let f = far(p, m);
    let v = (f - r) / t;
    (v.abs() < 1.0).then(|| metal([(p[0] - m[0]) / f * v, (p[1] - m[1]) / f * v, sqrt(1.0 - v * v)], color, 0.8))
}
/// A standing rod.
fn rod(p: [f32; 2], x: f32, r: f32, [top, low]: [f32; 2], color: V3, dirt: f32) -> Option<[f32; 4]> {
    let v = (p[0] - x) / r;
    (v.abs() < 1.0 && p[1] > top && p[1] < low).then(|| metal([v, (smooth(low - 0.9, low, p[1]) - smooth(top + 0.9, top, p[1])) * 0.8, sqrt(1.0 - v * v)], color, dirt))
}

/// What is mounted beside the case.
fn beside(meter: Meter, p: [f32; 2], dirt: f32) -> Option<[f32; 4]> {
    // The lamp sits in a ring at the right shoulder.
    if far(p, LAMP) < 2.2 {
        return Some([0.06, 0.04, 0.03, 1.0]);
    }
    if let Some(c) = hoop(p, LAMP, 2.9, 0.95, BRASS) {
        return Some(c);
    }
    // Left and right alike, `x` counts from the outer border.
    let x = p[0].min(SIZE[0] - p[0]);
    let q = [if p[0] < MID[0] { p[0] } else { 2.0 * MID[0] - p[0] }, p[1]];
    match meter {
        Steam => {
            // A pipe comes from below, turns and ends in the case.
            if let Some(c) = rod(p, 4.0, 3.9, [33.5, 38.5], BRASS, dirt).or_else(|| rod(p, 4.0, 2.5, [29.0, 46.0], COPPER, dirt)) {
                return Some(c);
            }
            if p[0] < 9.0 && p[1] <= 29.0 {
                if let Some(c) = hoop(p, [9.0, 29.0], 5.0, 2.5, COPPER) {
                    return Some(c);
                }
            }
            let v = (p[1] - 24.0) / 2.5;
            if (9.0..14.0).contains(&p[0]) && v.abs() < 1.0 {
                return Some(metal([0.0, v, sqrt(1.0 - v * v)], COPPER, dirt));
            }
            // A red wheel for the valve at the other side.
            let m = [48.3, 35.0];
            let f = far(p, m);
            if let Some(c) = knob(p, m, 1.5, BRASS).or_else(|| hoop(p, m, 4.4, 1.1, [0.72, 0.13, 0.08])) {
                return Some(c);
            }
            let turn = fract(atan2(p[1] - m[1], p[0] - m[0]) / TAU * 5.0 + 0.1) - 0.5;
            if f < 4.4 && turn.abs() * f * TAU / 5.0 < 0.65 {
                return Some(metal([0.0, 0.0, 1.0], [0.60, 0.11, 0.07], dirt));
            }
            let v = (p[1] - 35.0) / 1.6;
            (v.abs() < 1.0 && (38.0..46.0).contains(&p[0])).then(|| metal([0.0, v, sqrt(1.0 - v * v)], BRASS, dirt))
        }
        Power => {
            // Porcelain in ribs, a brass cap and a wire over the shoulder.
            let low = if p[0] < MID[0] { 11.0 } else { 15.5 };
            if let Some(c) = knob(p, [if p[0] < MID[0] { 4.2 } else { SIZE[0] - 4.2 }, low], 2.0, BRASS) {
                return Some(c);
            }
            if p[1] > low && p[1] < 36.0 {
                let wave = sin((p[1] - low) * TAU / 4.2);
                let r = 3.1 + 0.9 * wave;
                let v = (x - 4.2) / r;
                if v.abs() < 1.0 {
                    let side = if p[0] < MID[0] { v } else { -v };
                    let c = metal([side, -0.6 * cos((p[1] - low) * TAU / 4.2), sqrt(1.0 - v * v) + 0.3], [0.86, 0.82, 0.74], 0.75 + 0.25 * dirt);
                    return Some(c);
                }
            }
            if let Some(c) = rod(p, if p[0] < MID[0] { 4.2 } else { SIZE[0] - 4.2 }, 3.6, [36.0, 40.0], BRASS, dirt) {
                return Some(c);
            }
            let v = (p[1] - 38.0) / 1.5;
            (v.abs() < 1.0 && (4.0..18.0).contains(&x)).then(|| metal([0.0, v, sqrt(1.0 - v * v)], COPPER, dirt))
        }
        Load => {
            // Links of a chain, every other one seen from its edge.
            if p[0] > MID[0] && p[1] < 11.0 {
                return None;
            }
            let n = fract(p[1] / 9.2) * 9.2;
            if let Some(c) = (n > 5.4 && (q[0] - 4.2).abs() < 0.85).then(|| (q[0] - 4.2) / 0.85).or((n < 1.2 && (q[0] - 4.2).abs() < 0.85).then(|| (q[0] - 4.2) / 0.85)) {
                return Some(metal([c, 0.0, sqrt(1.0 - c * c)], STEEL, dirt));
            }
            let y = (n - 3.3).abs() - 1.5;
            let f = sqrt((q[0] - 4.2) * (q[0] - 4.2) + y.max(0.0) * y.max(0.0));
            let v = (f - 2.2) / 0.95;
            if v.abs() < 1.0 {
                let side = if p[0] < 4.2 || (p[0] > MID[0] && p[0] < SIZE[0] - 4.2) { -v } else { v };
                return Some(metal([side, 0.0, sqrt(1.0 - v * v)], STEEL, dirt));
            }
            // An arm from the chain to the case.
            let v = (p[1] - 23.0) / 1.5;
            (v.abs() < 1.0 && (4.0..12.0).contains(&x)).then(|| metal([0.0, v, sqrt(1.0 - v * v)], BRASS, dirt))
        }
        Heat => {
            // Thin fins on a pipe through the case.
            let fins = fract(x / 2.3);
            if (1.2..8.0).contains(&x) && (p[1] - 23.0).abs() < 8.5 && fins < 0.55 {
                return Some(metal([(fins - 0.27) * 2.2, (p[1] - 23.0) / 14.0, 0.7], COPPER, dirt));
            }
            let v = (p[1] - 23.0) / 3.0;
            (v.abs() < 1.0 && x < 14.0).then(|| metal([0.0, v, sqrt(1.0 - v * v)], scale(COPPER, 0.75), dirt))
        }
        Plain => None,
    }
}

/// The ring around the glass.
fn ring(meter: Meter, p: [f32; 2], dirt: f32) -> Option<[f32; 4]> {
    let f = far(p, MID);
    let out = [(p[0] - MID[0]) / f.max(0.01), (p[1] - MID[1]) / f.max(0.01)];
    let angle = atan2(out[1], out[0]) / TAU;
    let edge = match meter {
        // Teeth all around the balance.
        Load => if (fract(angle * 22.0) - 0.5).abs() < 0.27 { CASE } else { CASE - 1.5 },
        _ => CASE - 0.1,
    };
    if !(FACE..edge).contains(&f) {
        return None;
    }
    let count = match meter { Steam => 8.0, Heat | Plain => 6.0, _ => 4.0 };
    if meter != Power {
        let a = (floor(angle * count) + 0.5) / count * TAU;
        let m = [MID[0] + cos(a) * 18.0, MID[1] + sin(a) * 18.0];
        if let Some(c) = knob(p, m, 1.05, if meter == Load { BRASS } else { IRON }) {
            return Some(c);
        }
        if far(p, m) < 1.5 {
            return Some(metal([0.0, 0.0, 1.0], scale(BRASS, 0.45), dirt));
        }
    }
    // Falls to the outside, a groove, then a lip that holds the glass.
    let lean = smooth(CASE - 1.6, CASE, f) * 1.5 - smooth(17.3, 16.9, f) * smooth(16.4, 16.8, f) * 1.6 + smooth(16.3, 15.7, f) * -0.9;
    let mut n = [out[0] * lean, out[1] * lean, 0.8];
    let mut color = match meter { Load => mix3(VERDIGRIS, BRASS, smooth(0.34, 0.58, dirt)), Heat => COPPER, _ => BRASS };
    if f < 16.9 {
        color = BRASS;
    } else if meter == Power {
        // Knurled, to be turned by hand.
        let k = sin(angle * TAU * 44.0) * 0.55;
        (n[0], n[1]) = (n[0] - out[1] * k, n[1] + out[0] * k);
    }
    Some(metal(n, color, dirt))
}

/// The name plate on a face.
fn plate(p: [f32; 2], dirt: f32) -> [f32; 4] {
    metal([0.0, p[1] * 0.25, 0.9], BRASS, dirt)
}

/// Ticks, colours and decoration below the needle.
fn face(meter: Meter, p: [f32; 2], dirt: f32) -> [f32; 4] {
    let d = [p[0] - MID[0], p[1] - MID[1]];
    let f = far(p, MID);
    // The same way around as the needle, 0 to 1 on the scale.
    let v = fract((atan2(d[1], d[0]) / PI - 0.75) / 2.0) * 2.0 / 1.5;
    let (ground, ink) = match meter {
        Power => (mix3([0.30, 0.15, 0.05], [0.07, 0.045, 0.035], smooth(3.0, FACE, f)), [0.98, 0.74, 0.34]),
        // Old paper, brown towards the border.
        _ => (scale(mix3([0.97, 0.91, 0.75], [0.74, 0.60, 0.38], smooth(8.0, FACE + 1.0, f) * (0.45 + 0.6 * dirt)), 0.90 + 0.12 * dirt), [0.13, 0.08, 0.05]),
    };
    let mut c = [ground[0], ground[1], ground[2], 1.0];
    if v <= 1.0 {
        if (12.6..14.7).contains(&f) {
            let color = match meter {
                Heat => mix3([0.20, 0.42, 0.62], [0.86, 0.42, 0.12], smooth(0.1, 0.75, v)),
                Power => [0.62, 0.42, 0.14],
                Load => [0.50, 0.38, 0.20],
                Plain => mix3([0.62, 0.50, 0.28], [0.30, 0.46, 0.34], v),
                Steam => [0.22, 0.46, 0.30],
            };
            let color = if v > FULL && meter != Plain { [0.80, 0.14, 0.08] } else { color };
            c = over(c, [color[0], color[1], color[2], 0.92]);
        }
        // Ten steps, every other one longer.
        let n = floor(v * 10.0 + 0.5);
        let off = (v - n / 10.0).abs() * 1.5 * PI * f;
        let long = n as i32 % 2 == 0;
        if off < if long { 0.55 } else { 0.32 } && f < 14.7 && f > if long { 9.9 } else { 11.6 } {
            c = [ink[0], ink[1], ink[2], 1.0];
        }
        if (12.3..12.7).contains(&f) {
            c = over(c, [ink[0], ink[1], ink[2], 0.8]);
        }
    }
    // A name plate, a flash, a well for the gear or a drop.
    let low = [d[0], d[1] - 8.6];
    match meter {
        Steam if low[0].abs() < 4.6 && low[1].abs() < 1.7 => return plate(low, dirt),
        Power => {
            let bolt = low[0] + low[1] * 0.55 - 0.1 + if (0.0..0.9).contains(&low[1]) { 0.9 } else { 0.0 };
            if low[1].abs() < 3.6 && bolt.abs() < 0.35 + 0.75 * (1.0 - low[1].abs() / 3.6) {
                c = [1.0, 0.80, 0.32, 1.0];
            }
        }
        Load => {
            let w = far(p, [MID[0], MID[1] + 7.6]);
            if w < 5.6 {
                return if w > 4.9 { metal([low[0] / -6.0, (low[1] + 1.0) / -6.0, 0.7], BRASS, dirt) } else { [0.09, 0.065, 0.05, 1.0] };
            }
        }
        Heat => {
            let w = 1.9 * smooth(-4.2, 0.9, low[1]);
            if low[1] < 0.9 && low[1] > -4.2 && low[0].abs() < w || far(low, [0.0, 0.9]) < 1.9 {
                c = [0.78, 0.20, 0.09, 1.0];
            }
        }
        _ => {}
    }
    // The ring throws its shadow on the face.
    over(c, [0.05, 0.02, 0.0, 0.60 * smooth(FACE - 3.0, FACE + 0.6, far(p, [MID[0] + 0.9, MID[1] + 1.3]))])
}

/// A knurled knob to be turned by hand, its mark looks to the right above.
fn grip(p: [f32; 2], dirt: f32) -> Option<[f32; 4]> {
    const R: f32 = 9.6;
    let d = [p[0] - MID[0], p[1] - MID[1]];
    let f = far(p, MID);
    if f >= R {
        // Its shadow on the face.
        let s = far(p, [MID[0] + 1.0, MID[1] + 1.6]);
        return (f < FACE).then(|| [0.05, 0.02, 0.0, 0.60 * smooth(R + 2.2, R - 1.0, s)]);
    }
    let out = [d[0] / f.max(0.01), d[1] / f.max(0.01)];
    let (along, across) = ((d[0] - d[1]) * 0.7071, (d[0] + d[1]) * 0.7071);
    if across.abs() < 0.75 && along > 2.6 && along < 8.2 {
        return Some([0.16, 0.07, 0.04, 1.0]);
    }
    // Knurled outside, a step, then a cap that is slightly bent.
    let (lean, k) = if f > 7.0 { (smooth(8.2, R, f) * 1.6, sin(atan2(out[1], out[0]) * 30.0) * 0.55) } else { (smooth(5.8, 7.0, f) * 1.3 + f * 0.03, 0.0) };
    Some(metal([out[0] * lean - out[1] * k, out[1] * lean + out[0] * k, 0.8], BRASS, dirt))
}

/// Every pixel is the middle of some points.
fn fine(place: [usize; 4], size: [f32; 2], put: &mut dyn FnMut(usize, usize, [f32; 4]), paint: &dyn Fn([f32; 2]) -> [f32; 4]) {
    const FINE: usize = 4;
    let [x0, y0, x1, y1] = place;
    let step = [size[0] / (x1 - x0) as f32, size[1] / (y1 - y0) as f32];
    for y in y0..y1 {
        for x in x0..x1 {
            let mut sum = [0.0f32; 4];
            for k in 0..FINE * FINE {
                let at = |n: usize, i: usize| n as f32 + (i as f32 + 0.5) / FINE as f32;
                let c = paint([at(x - x0, k % FINE) * step[0], at(y - y0, k / FINE) * step[1]]);
                (0..3).for_each(|i| sum[i] += c[i] * c[3]);
                sum[3] += c[3];
            }
            let a = sum[3].max(1e-3);
            put(x, y, [sum[0] / a, sum[1] / a, sum[2] / a, sum[3] / (FINE * FINE) as f32]);
        }
    }
}

/// Paint all instruments and their glass onto the page of the dress.
pub fn paint(scale: f32, put: &mut dyn FnMut(usize, usize, [f32; 4])) {
    for meter in [Steam, Power, Load, Heat] {
        fine(meter.part().place(scale).map(|v| v as usize), SIZE, put, &|p| {
            let dirt = noise(p[0] * 0.30, p[1] * 0.30, 41) * 0.6 + noise(p[0] * 1.1, p[1] * 1.1, 42) * 0.4;
            if far(p, MID) < FACE {
                return face(meter, p, dirt);
            }
            ring(meter, p, dirt).or_else(|| beside(meter, p, dirt)).unwrap_or([0.0; 4])
        });
    }
    // Only the round case of the plain one, and the same below a knob.
    for part in [Part::Dial, Part::Knob] {
        fine(part.place(scale).map(|v| v as usize), [2.0 * CASE; 2], put, &|p| {
            let p = [p[0] + MID[0] - CASE, p[1] + MID[1] - CASE];
            let dirt = noise(p[0] * 0.30, p[1] * 0.30, 43) * 0.6 + noise(p[0] * 1.1, p[1] * 1.1, 44) * 0.4;
            let under = if far(p, MID) < FACE { face(Plain, p, dirt) } else { ring(Plain, p, dirt).unwrap_or([0.0; 4]) };
            let low = [p[0] - MID[0], p[1] - MID[1] - 8.6];
            match part {
                Part::Knob => grip(p, dirt).map_or(under, |c| over(under, c)),
                _ if low[0].abs() < 4.6 && low[1].abs() < 1.7 => plate(low, dirt),
                _ => under,
            }
        });
    }
    fine(Part::Pane.place(scale).map(|v| v as usize), [2.0; 2], put, &|p| {
        // Bent glass: a window above to the left, its light again below.
        let d = [p[0] - 1.0, p[1] - 1.0];
        let f = far(p, [1.0; 2]);
        if f > 0.99 {
            return [0.0; 4];
        }
        let c = [0.0, 0.0, 0.0, 0.22 * smooth(0.80, 0.99, f)];
        let moon = smooth(0.93, 0.87, f) * smooth(0.84, 0.92, far(d, [0.11, 0.15])) * smooth(0.25, -0.15, d[0] + d[1]);
        let c = over(c, [1.0, 0.98, 0.92, 0.42 * moon]);
        let low = smooth(0.94, 0.88, f) * smooth(0.74, 0.82, f) * smooth(0.95, 1.20, d[0] + d[1]);
        over(c, [1.0, 0.90, 0.68, 0.34 * low])
    });
}

impl Plates {
    /// The small round instrument of the windows, its needle shows 0 to 1.
    pub fn gauge(&mut self, [x, y]: [f32; 2], r: f32, value: f32) {
        let k = r / CASE;
        let round = |x: f32, y: f32, r: f32| Area::new(x - r, y - r, 2.0 * r, 2.0 * r);
        self.spot(round(x + 1.5 * k, y + 2.5 * k, 25.0 * k), [0.0, 0.0, 0.0, 0.75]);
        self.part(Plain.part(), round(x, y, r), 1.0);
        self.hand([x, y], k, value.clamp(0.0, 1.03), false, false);
        self.part(Part::Pane, round(x, y, (FACE + 0.5) * k), 1.0);
    }
    /// An instrument whose needle shows 0 to 1. `k` is the size of its
    /// drawing; `alone` leaves out what is mounted beside the case.
    pub fn meter(&mut self, meter: Meter, [x, y]: [f32; 2], k: f32, value: f32, warn: bool, alone: bool, time: f32) {
        let at = |p: [f32; 2]| [x + (p[0] - MID[0]) * k, y + (p[1] - MID[1]) * k];
        let spot = |m: [f32; 2], r: f32| { let p = at(m); Area::new(p[0] - r * k, p[1] - r * k, 2.0 * r * k, 2.0 * r * k) };
        self.spot(spot([MID[0] + 1.5, MID[1] + 2.5], 25.0), [0.0, 0.0, 0.0, 0.75]);
        let uv = meter.part().place(self.scale).map(|v| v / PAGE as f32);
        if alone {
            // Only the round case, cut out along its border.
            const STEPS: usize = 24;
            let corner = |i: usize| {
                let (a, r) = (i as f32 * TAU / STEPS as f32, CASE + 0.25);
                let p = [MID[0] + cos(a) * r, MID[1] + sin(a) * r];
                (at(p), [mix(uv[0], uv[2], p[0] / SIZE[0]), mix(uv[1], uv[3], p[1] / SIZE[1])], [1.0; 4])
            };
            for i in (1..STEPS - 1).step_by(2) {
                self.corners(2, [corner(0), corner(i), corner(i + 1), corner(0), corner(i + 1), corner(i + 2)]);
            }
        } else {
            let p = at([0.0; 2]);
            self.sheet(2, Area::new(p[0], p[1], SIZE[0] * k, SIZE[1] * k), uv, [1.0; 4], [1.0; 4]);
            let c = if warn { [1.0, 0.16, 0.06, 0.65 + 0.35 * sin(time * 7.0)] } else { [0.35, 1.0, 0.45, 0.85] };
            self.spot(spot(LAMP, 5.0), [c[0], c[1], c[2], c[3] * 0.45]);
            self.spot(spot(LAMP, 2.6), c);
            self.spot(spot([LAMP[0] - 0.5, LAMP[1] - 0.7], 1.1), [1.0, 1.0, 0.92, c[3]]);
        }
        match meter {
            Power => {
                // The wire behind the face never burns quite evenly.
                let g = 0.42 + 0.05 * sin(time * 9.0) * sin(time * 2.3);
                self.spot(spot(MID, 14.0), [1.0, 0.55, 0.14, g]);
            }
            Load => self.spun(Part::Small, at([MID[0], MID[1] + 7.6]), 4.6 * k, time * 0.5),
            _ => {}
        }
        // It trembles, the more so when there is too little.
        let shake = (sin(time * 11.0) * 0.6 + sin(time * 17.3) * 0.4) * if warn { 0.012 } else { 0.004 };
        self.hand([x, y], k, value.clamp(0.0, 1.03) + shake, warn, meter.dark());
        self.part(Part::Pane, spot(MID, FACE + 0.5), 1.0);
    }

    /// Needle with a counterweight, its shadow and the nut that holds it.
    fn hand(&mut self, [x, y]: [f32; 2], k: f32, value: f32, warn: bool, dark: bool) {
        let a = PI * (0.75 + 1.5 * value);
        let (c, s) = (cos(a), sin(a));
        let color = match (warn, dark) {
            (true, true) => [1.0, 0.30, 0.14, 1.0],
            (true, false) => [0.74, 0.08, 0.04, 1.0],
            (false, true) => [1.0, 0.88, 0.58, 1.0],
            _ => [0.09, 0.09, 0.14, 1.0],
        };
        for (off, color) in [(0.9, [0.0, 0.0, 0.0, 0.32]), (0.0, color)] {
            let white = [super::letters::WHITE[0], super::letters::WHITE[1]];
            // Along the needle and across it.
            let p = |l: f32, w: f32| ([x + (c * l - s * w + off) * k, y + (s * l + c * w + off * 1.2) * k], white, color);
            self.corners(0, [p(0.0, 1.15), p(0.0, -1.15), p(13.6, -0.18), p(0.0, 1.15), p(13.6, -0.18), p(13.6, 0.18)]);
            self.corners(0, [p(0.0, 0.7), p(0.0, -0.7), p(-4.2, -0.7), p(0.0, 0.7), p(-4.2, -0.7), p(-4.2, 0.7)]);
            self.dot(p(-4.9, 0.0).0, 1.55 * k, color);
        }
        self.dot([x, y], 2.9 * k, [0.20, 0.12, 0.05, 1.0]);
        self.dot([x, y], 2.4 * k, [0.80, 0.58, 0.27, 1.0]);
        self.spot(Area::new(x - 2.4 * k, y - 2.6 * k, 3.2 * k, 3.2 * k), [1.0, 0.95, 0.78, 0.95]);
    }

    /// A piece of the dress, turned around its middle.
    fn spun(&mut self, part: Part, [x, y]: [f32; 2], r: f32, turn: f32) {
        let uv = part.place(self.scale).map(|v| v / PAGE as f32);
        let (c, s) = (cos(turn) * r, sin(turn) * r);
        let p = [(-1.0, -1.0, 0, 1), (-1.0, 1.0, 0, 3), (1.0, 1.0, 2, 3), (1.0, -1.0, 2, 1)].map(|(a, b, u, v): (f32, f32, usize, usize)| ([x + a * c - b * s, y + a * s + b * c], [uv[u], uv[v]], [1.0; 4]));
        self.corners(2, [p[0], p[1], p[2], p[0], p[2], p[3]]);
    }

    /// A spot of light or shadow without a border.
    pub(super) fn spot(&mut self, a: Area, c: Color) {
        // `sheet` counts from the page of letters, half as wide as the whole one.
        self.sheet(0, a, DOT.map(|v| v * 2.0), c, c);
    }
}
