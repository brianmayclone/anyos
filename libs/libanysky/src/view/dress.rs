//! What plates, buttons and windows are made of: brass frames with brackets
//! and screws, name plates, gears, a glowing tube, dials and levers. All is
//! painted once for the current size of the letters, as heights in a light
//! from the left above, so nothing of it is a file.

use alloc::vec;
use alloc::vec::Vec;

use super::photo;
use super::shape::*;
use crate::math::*;

pub const PAGE: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Part {
    /// Nine pieces each, the corners keep their size.
    Frame, Thin, Name, Button, Hot, On, Slot, SlotHot, SlotOn,
    Tube, Dial, Gear, Small, Screw, Amber, Green, Lever, Knob, Drawing, Patina,
}

/// Place on the page and size, for letters of size 1, and how large the
/// corners are of those that are stretched.
const PLACES: [([u16; 4], u16); 20] = [
    ([0, 0, 96, 96], 34), ([98, 0, 48, 48], 14), ([98, 50, 64, 26], 20), ([164, 0, 36, 28], 11), ([202, 0, 36, 28], 11), ([240, 0, 36, 28], 11),
    ([164, 30, 40, 40], 13), ([206, 30, 40, 40], 13), ([248, 30, 40, 40], 13),
    ([164, 72, 92, 36], 0), ([258, 72, 40, 40], 0), ([0, 98, 56, 56], 0), ([58, 98, 38, 38], 0), ([98, 98, 11, 11], 0), ([111, 98, 14, 14], 0), ([127, 98, 14, 14], 0),
    ([98, 114, 40, 30], 0), ([140, 114, 40, 40], 0), ([200, 114, 110, 110], 0), ([0, 158, 24, 96], 0),
];

impl Part {
    /// Size of the whole and of a corner.
    pub fn size(self) -> ([f32; 2], f32) {
        let (p, c) = PLACES[self as usize];
        ([f32::from(p[2]), f32::from(p[3])], f32::from(c))
    }
    /// Left, top, right, bottom on the page in pixels.
    pub fn place(self, scale: f32) -> [f32; 4] {
        let p = PLACES[self as usize].0.map(f32::from);
        [p[0], p[1], p[0] + p[2], p[1] + p[3]].map(|v| floor(v * scale))
    }
}

const BRASSY: V3 = [0.62, 0.465, 0.25];
/// The same for photographed parts.
const METAL: Paint = [0.47, 0.345, 0.18, 0.9];

/// Up at one border of a strip, down at the other, rounded by `r`.
fn strip(d: f32, wide: f32, r: f32) -> f32 {
    smooth(0.0, r, d).min(smooth(0.0, r, wide - d))
}
/// Inside distance to the border of a rounded box.
fn inside([x, y]: [f32; 2], [w, h]: [f32; 2], r: f32) -> f32 {
    let q = [(x - w / 2.0).abs() - w / 2.0 + r, (y - h / 2.0).abs() - h / 2.0 + r];
    let out = [q[0].max(0.0), q[1].max(0.0)];
    r - sqrt(out[0] * out[0] + out[1] * out[1]) - q[0].max(q[1]).min(0.0)
}
/// A slotted screw as height.
fn screw(p: [f32; 2], at: [f32; 2], r: f32, turn: f32) -> f32 {
    let d = [p[0] - at[0], p[1] - at[1]];
    let far = sqrt(d[0] * d[0] + d[1] * d[1]);
    let across = (d[0] * cos(turn) + d[1] * sin(turn)).abs();
    let slot = if across < r * 0.16 { 0.55 } else { 1.0 };
    let well = smooth(r + 1.0, r + 0.2, far) * 0.6;
    if far < r { (1.0 - far * far / (r * r) * 0.45) * 1.5 * slot } else { -well }
}
/// Distance to the corner for all four alike.
fn mirror([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 2] {
    [x.min(w - x), y.min(h - y)]
}

/// Height, colour and cover of one point of a part that is stretched.
fn relief(part: Part, p: [f32; 2]) -> (f32, V3, f32) {
    let (size, _) = part.size();
    let q = mirror(p, size);
    match part {
        Part::Frame => {
            let d = inside(p, size, 5.0);
            let band = strip(d, 7.5, 1.6) * 1.5 - strip(d - 2.6, 2.4, 0.8) * 0.5;
            // Brackets with a rounded cut at their inner side.
            let cut = sqrt((q[0] - 31.0) * (q[0] - 31.0) + (q[1] - 31.0) * (q[1] - 31.0)) - 20.0;
            let edge = (28.0 - q[0].max(q[1])).min(cut).min(d - 0.4);
            let bracket = smooth(0.0, 1.6, edge) * 2.4;
            let cover = if edge > 0.0 || (d > 0.0 && d < 7.5) { 1.0 } else { 0.0 };
            let turn = if p[0] < 48.0 { 0.9 } else { 2.3 } + if p[1] < 48.0 { 0.0 } else { 0.7 };
            let screws = if edge > 0.0 { screw(q, [9.0, 9.0], 3.7, turn) } else { 0.0 };
            // A soft shadow falls on what is inside.
            let shade = if cover == 0.0 && d > 0.0 { (0.55 * smooth(12.5, 7.5, d)).max(0.5 * smooth(-3.5, 0.0, edge)) } else { 0.0 };
            if cover > 0.0 { (band.max(bracket) + screws, BRASSY, 1.0) } else { (0.0, [0.0; 3], shade) }
        }
        Part::Thin => {
            let d = inside(p, size, 5.0);
            let band = strip(d, 4.6, 1.5) * 1.6;
            if d > 0.0 && d < 4.6 { (band, BRASSY, 1.0) } else { (0.0, [0.0; 3], if d > 0.0 { 0.45 * smooth(8.0, 4.6, d) } else { 0.0 }) }
        }
        Part::Name => {
            // Its ends are drawn in around a screw.
            let cut = sqrt(q[0] * q[0] + q[1] * q[1]) - 7.0;
            let d = inside(p, size, 1.0).min(cut);
            let rim = strip(d - 2.0, 2.2, 0.9) * 0.8;
            let screws = screw([q[0], p[1]], [9.0, size[1] / 2.0], 2.6, 0.5);
            (smooth(0.0, 1.8, d) * 1.6 + rim + screws, [0.74, 0.55, 0.28], smooth(-0.3, 0.5, d))
        }
        Part::Button | Part::Hot | Part::On => {
            let cut = q[0] + q[1] - 4.5;
            let d = inside(p, size, 1.0).min(cut * 0.7);
            let face = d > 2.6;
            let color = match (part, face) {
                (Part::On, true) => mix3([1.0, 0.78, 0.40], [0.86, 0.58, 0.24], p[1] / size[1]),
                (Part::Hot, true) => mix3([0.50, 0.36, 0.20], [0.34, 0.235, 0.13], p[1] / size[1]),
                (_, true) => mix3([0.31, 0.235, 0.16], [0.20, 0.145, 0.10], p[1] / size[1]),
                (Part::Button, _) => [0.52, 0.38, 0.20],
                _ => [0.86, 0.64, 0.32],
            };
            let h = if face { 1.0 + smooth(2.6, 4.2, d) * 0.7 } else { smooth(0.0, 1.2, d) * 2.0 };
            (h, color, smooth(-0.3, 0.5, d))
        }
        Part::Slot | Part::SlotHot | Part::SlotOn => {
            let d = inside(p, size, 5.0);
            if d < 4.2 {
                let rim = strip(d, 4.2, 1.4) * 1.8;
                return (rim, if part == Part::Slot { [0.50, 0.365, 0.19] } else { [0.88, 0.65, 0.33] }, smooth(-0.3, 0.5, d));
            }
            let light = match part { Part::SlotOn => [0.95, 0.58, 0.18], Part::SlotHot => [0.36, 0.27, 0.15], _ => [0.115, 0.135, 0.135] };
            let far = sqrt((p[0] - 20.0) * (p[0] - 20.0) + (p[1] - 20.0) * (p[1] - 20.0)) / 22.0;
            (0.0, scale(light, (1.15 - far * 0.55) * smooth(3.6, 7.5, d).max(0.35)), 1.0)
        }
        Part::Patina => {
            let d = p[0].min(size[0] - p[0]);
            let rust = noise(p[0] * 0.13, p[1] * 0.05, 5) * 0.6 + noise(p[0] * 0.4, p[1] * 0.16, 6) * 0.4;
            (rust * 0.5 + strip(d, 40.0, 1.0), mix3([0.17, 0.36, 0.29], [0.36, 0.20, 0.10], smooth(0.52, 0.66, rust)), 1.0)
        }
        _ => {
            // Lamps and a single screw.
            let c = [size[0] / 2.0, size[1] / 2.0];
            let d = [p[0] - c[0], p[1] - c[1]];
            let far = sqrt(d[0] * d[0] + d[1] * d[1]);
            if part == Part::Screw {
                return (screw(p, c, 4.0, 0.8) + 0.5, [0.78, 0.58, 0.30], smooth(5.2, 4.4, far));
            }
            let light = if part == Part::Amber { [1.0, 0.66, 0.24] } else { [0.35, 1.0, 0.50] };
            if far < 4.0 {
                let glint = smooth(2.2, 0.4, sqrt((d[0] + 1.3) * (d[0] + 1.3) + (d[1] + 1.5) * (d[1] + 1.5)));
                return (0.0, mix3(scale(light, 1.25 - far * 0.09), [1.0; 3], glint * 0.7), 1.0);
            }
            (strip(far - 4.0, 2.2, 0.9), [0.60, 0.44, 0.23], smooth(6.4, 5.8, far))
        }
    }
}

/// The page for letters of this size.
pub fn page(scale: f32) -> Vec<u8> {
    let mut out = vec![0u8; PAGE * PAGE * 4];
    let mut put = |x: usize, y: usize, c: [f32; 4]| {
        if x < PAGE && y < PAGE {
            out[(y * PAGE + x) * 4..][..4].copy_from_slice(&c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
        }
    };
    use Part::*;
    let sun = normalize([-0.45, -0.70, 0.62]);
    for part in [Frame, Thin, Name, Button, Hot, On, Slot, SlotHot, SlotOn, Screw, Amber, Green, Patina] {
        let [x0, y0, x1, y1] = part.place(scale).map(|v| v as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = [(x - x0) as f32 + 0.5, (y - y0) as f32 + 0.5].map(|v| v / scale);
                const E: f32 = 0.35;
                let (_, color, cover) = relief(part, p);
                let h = |dx: f32, dy: f32| relief(part, [p[0] + dx, p[1] + dy]).0;
                let slope = [(h(-E, 0.0) - h(E, 0.0)) / (2.0 * E), (h(0.0, -E) - h(0.0, E)) / (2.0 * E)];
                let n = normalize([slope[0], slope[1], 1.0]);
                let glows = matches!(part, Amber | Green) && color[0].max(color[1]) > 0.9;
                if color == [0.0; 3] || glows {
                    put(x, y, [color[0], color[1], color[2], cover]);
                    continue;
                }
                // Dirt and fine scratches along the longer side.
                let dirt = noise(p[0] * 0.30, p[1] * 0.30, 21) * 0.6 + noise(p[0] * 1.1, p[1] * 1.1, 22) * 0.4;
                let d = dot(n, sun).max(0.0);
                let shine = normalize(add(sun, [0.0, 0.0, 1.0]));
                let s = dot(n, shine).max(0.0);
                let s = { let q = s * s * s * s; let q = q * q; q * q };
                let light = (0.30 + 1.05 * d) * (0.76 + 0.40 * dirt);
                let c: V3 = core::array::from_fn(|i| color[i] * light + s * s * 0.20 * [1.0, 0.86, 0.60][i]);
                put(x, y, [c[0], c[1], c[2], cover]);
            }
        }
    }
    // Machine parts, photographed from the front.
    for (part, shape) in [(Tube, tube()), (Dial, dial()), (Gear, gear(12, 5)), (Small, gear(9, 4)), (Lever, lever()), (Knob, knob())] {
        let [x0, y0, x1, y1] = part.place(scale).map(|v| v as usize);
        let picture = photo::take(&shape, &ONE, [x1 - x0, y1 - y0], 3, 1.0);
        for (i, c) in picture.iter().enumerate() {
            put(x0 + i % (x1 - x0), y0 + i / (x1 - x0), *c);
        }
    }
    drawing(scale, &mut put);
    super::bench::picture(&mut put);
    out
}

/// A gear as a line drawing in green, for behind the glass.
fn drawing(scale: f32, put: &mut dyn FnMut(usize, usize, [f32; 4])) {
    let [x0, y0, x1, y1] = Part::Drawing.place(scale).map(|v| v as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = [((x - x0) as f32 + 0.5) / scale - 55.0, ((y - y0) as f32 + 0.5) / scale - 55.0];
            let (r, a) = (sqrt(p[0] * p[0] + p[1] * p[1]), atan2(p[1], p[0]));
            const TEETH: f32 = 18.0;
            let tooth = fract(a / TAU * TEETH);
            let rim = if tooth < 0.5 { 52.0 } else { 45.0 };
            let flank = tooth.min((tooth - 0.5).abs()).min(1.0 - tooth) * r * TAU / TEETH;
            let mut near = (r - rim).abs();
            if r > 45.0 && r < 52.0 {
                near = near.min(flank);
            }
            for q in [38.0, 35.0, 17.0, 13.0, 6.0] {
                near = near.min((r - q).abs());
            }
            if r > 17.0 && r < 35.0 {
                let spoke = (fract(a / TAU * 6.0) - 0.5).abs() * r * TAU / 6.0;
                near = near.min((spoke - 3.0).abs());
            }
            put(x, y, [0.32, 0.95, 0.62, smooth(1.0, 0.25, near)]);
        }
    }
}

fn fine() -> Shape {
    Shape::new(Detail::BEST)
}
fn gear(teeth: usize, spokes: usize) -> Shape {
    let mut s = fine();
    s.paint(METAL).gear(1.0, 0.16, teeth);
    s.within(turned(0, PI / 2.0), |s| { s.ring([0.0; 3], 0.70, 0.05, 20).ring([0.0; 3], 0.24, 0.05, 14); });
    for k in 0..spokes {
        let a = k as f32 * TAU / spokes as f32;
        s.paint(IRON).ball([cos(a) * 0.46, sin(a) * 0.46, 0.09], [0.05, 0.05, 0.03], 6);
    }
    s.paint(COPPER).ball([0.0, 0.0, 0.12], [0.11, 0.11, 0.08], 10);
    s
}
/// A glass tube with a glowing wire between two caps.
fn tube() -> Shape {
    let mut s = fine();
    for z in [-1.0f32, 1.0] {
        s.within(mul(&moved([0.62 * z, 0.0, 0.0]), &turned(2, -PI / 2.0 * z)), |s| {
            s.paint(METAL).lathe([0.0; 3], &[[0.0, 0.42], [0.06, 0.46], [0.12, 0.42], [0.14, 0.34], [0.22, 0.34], [0.26, 0.40], [0.32, 0.36], [0.44, 0.20], [0.50, 0.11], [0.72, 0.09], [0.72, 0.0]], 16, false);
        });
        s.paint(METAL).block([0.66 * z, 0.38, 0.0], [0.09, 0.14, 0.09]).block([0.66 * z, -0.52, 0.0], [0.09, 0.14, 0.09]);
    }
    s.paint([1.0, 0.45, 0.10, 1.9]).tube([-0.62, 0.0, -0.2], [0.62, 0.0, -0.2], 0.30, 0.30, 14);
    for z in [-0.07, 0.07] {
        s.paint([1.0, 0.90, 0.55, 1.98]).tube([-0.62, z, 0.12], [0.62, z, 0.12], 0.03, 0.03, 6);
    }
    s.paint([1.0, 0.80, 0.50, 3.16]).tube([-0.62, 0.0, 0.0], [0.62, 0.0, 0.0], 0.36, 0.36, 16);
    s
}
fn dial() -> Shape {
    let mut s = fine();
    s.within(turned(0, PI / 2.0), |s| {
        s.paint(METAL).lathe([0.0; 3], &[[0.0, 1.0], [0.10, 1.0], [0.18, 0.93], [0.16, 0.84], [0.06, 0.80]], 24, true);
        s.paint([0.88, 0.82, 0.66, 1.0]).lathe([0.0; 3], &[[0.05, 0.82], [0.05, 0.0]], 24, false);
    });
    for k in 0..13 {
        let a = PI * (1.25 - 1.5 * k as f32 / 12.0);
        let long = if k % 3 == 0 { 0.16 } else { 0.09 };
        s.paint([0.10, 0.08, 0.06, 0.0]).within(mul(&turned(2, a), &moved([0.66, 0.0, 0.07])), |s| { s.block([0.0, -0.015, 0.0], [long, 0.03, 0.01]); });
    }
    s
}
fn knob() -> Shape {
    let mut s = dial();
    s.within(turned(0, PI / 2.0), |s| {
        s.paint(METAL).lathe([0.0; 3], &[[0.06, 0.52], [0.16, 0.52], [0.18, 0.40], [0.34, 0.36], [0.36, 0.30], [0.36, 0.0]], 18, false);
    });
    s.paint(IRON).within(turned(2, 0.6), |s| { s.block([0.0, 0.05, 0.38], [0.05, 0.28, 0.02]); });
    s
}
fn lever() -> Shape {
    let mut s = fine();
    s.within(turned(0, PI / 2.0), |s| {
        s.paint(METAL).lathe([-0.35, 0.0, 0.0], &[[0.0, 0.62], [0.08, 0.62], [0.12, 0.54], [0.12, 0.26], [0.22, 0.22], [0.22, 0.0]], 18, false).rivets([-0.35, 0.12, 0.0], 0.42, 0.10, 6);
    });
    s.paint(STEEL).tube([-0.35, 0.0, 0.26], [0.55, 0.45, 0.30], 0.085, 0.055, 8);
    s.paint(METAL).ball([0.62, 0.485, 0.30], [0.14; 3], 10);
    s
}
