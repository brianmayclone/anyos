//! Everything flat in front of the world: brass plates, text and pictures.
//! Places are pixels from the left upper corner.

use alloc::vec;
use alloc::vec::Vec;

use super::buildings;
use super::letters::{Font, Letters, WHITE};
use super::shape::{Shape, FLOATS};
use super::vehicles;
use crate::math::*;
use crate::rules::{goods, kinds, Good, Kind};

pub type Color = [f32; 4];
pub const INK: Color = [0.93, 0.87, 0.74, 1.0];
pub const PALE: Color = [0.70, 0.63, 0.51, 1.0];
pub const GOLD: Color = [0.98, 0.76, 0.34, 1.0];
pub const GREEN: Color = [0.45, 0.95, 0.55, 1.0];
pub const RED: Color = [1.0, 0.45, 0.32, 1.0];

/// Position 2, part of the picture 2, colour 4.
pub const FLAT: usize = 8;

pub struct Plates {
    pub v: Vec<f32>,
    /// Which picture (0 letters, 1 icons) and how many corners, in order.
    pub runs: Vec<(u8, i32)>,
    pub size: [f32; 2],
    pub scale: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area { x, y, w, h }
    }
    pub fn has(&self, [x, y]: [f32; 2]) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn inner(&self, d: f32) -> Area {
        Area::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
}

impl Plates {
    pub fn new(size: [f32; 2], scale: f32) -> Plates {
        Plates { v: Vec::new(), runs: Vec::new(), size, scale }
    }
    fn corners(&mut self, page: u8, p: [([f32; 2], [f32; 2], Color); 6]) {
        for ([x, y], uv, c) in p {
            self.v.extend_from_slice(&[x / self.size[0] * 2.0 - 1.0, 1.0 - y / self.size[1] * 2.0, uv[0], uv[1], c[0], c[1], c[2], c[3]]);
        }
        match self.runs.last_mut() {
            Some(r) if r.0 == page => r.1 += 6,
            _ => self.runs.push((page, 6)),
        }
    }
    fn sheet(&mut self, page: u8, a: Area, uv: [f32; 4], top: Color, low: Color) {
        let c = [([a.x, a.y], [uv[0], uv[1]], top), ([a.x, a.y + a.h], [uv[0], uv[3]], low), ([a.x + a.w, a.y + a.h], [uv[2], uv[3]], low), ([a.x + a.w, a.y], [uv[2], uv[1]], top)];
        self.corners(page, [c[0], c[1], c[2], c[0], c[2], c[3]]);
    }
    pub fn fill(&mut self, a: Area, c: Color) {
        self.sheet(0, a, WHITE, c, c);
    }
    pub fn fade(&mut self, a: Area, top: Color, low: Color) {
        self.sheet(0, a, WHITE, top, low);
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], wide: f32, c: Color) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = sqrt(d[0] * d[0] + d[1] * d[1]).max(0.01);
        let n = [-d[1] / l * wide / 2.0, d[0] / l * wide / 2.0];
        let uv = [WHITE[0], WHITE[1]];
        let p = [[a[0] + n[0], a[1] + n[1]], [a[0] - n[0], a[1] - n[1]], [b[0] - n[0], b[1] - n[1]], [b[0] + n[0], b[1] + n[1]]].map(|p| (p, uv, c));
        self.corners(0, [p[0], p[1], p[2], p[0], p[2], p[3]]);
    }
    /// Dark plate in a brass frame with a screw in every corner.
    pub fn plate(&mut self, a: Area) {
        let k = self.scale;
        self.fill(Area::new(a.x + 2.0 * k, a.y + 3.0 * k, a.w, a.h), [0.0, 0.0, 0.0, 0.35]);
        self.fade(a, [0.72, 0.52, 0.23, 1.0], [0.38, 0.25, 0.10, 1.0]);
        self.fade(a.inner(k.max(1.0)), [0.90, 0.70, 0.36, 1.0], [0.55, 0.38, 0.16, 1.0]);
        self.fade(a.inner(2.0 * k), [0.115, 0.095, 0.082, 0.97], [0.075, 0.062, 0.055, 0.97]);
        if a.w > 60.0 * k && a.h > 40.0 * k {
            let r = 5.0 * k;
            for (x, y) in [(a.x + r + k, a.y + r + k), (a.x + a.w - r - k, a.y + r + k), (a.x + r + k, a.y + a.h - r - k), (a.x + a.w - r - k, a.y + a.h - r - k)] {
                self.dot([x, y], 2.6 * k, [0.80, 0.60, 0.28, 1.0]);
                self.line([x - 1.6 * k, y - 1.2 * k], [x + 1.6 * k, y + 1.2 * k], k.max(1.0), [0.25, 0.16, 0.07, 1.0]);
            }
        }
    }
    pub fn button(&mut self, a: Area, hot: bool, on: bool) {
        let k = self.scale;
        let (top, low) = match (on, hot) {
            (true, _) => ([0.96, 0.74, 0.38, 1.0], [0.74, 0.52, 0.23, 1.0]),
            (_, true) => ([0.40, 0.29, 0.16, 1.0], [0.28, 0.19, 0.10, 1.0]),
            _ => ([0.24, 0.185, 0.13, 1.0], [0.155, 0.115, 0.08, 1.0]),
        };
        self.fill(a, if on || hot { GOLD } else { [0.50, 0.37, 0.18, 1.0] });
        self.fade(a.inner(k.max(1.0)), top, low);
    }
    pub fn dot(&mut self, [x, y]: [f32; 2], r: f32, c: Color) {
        let uv = [WHITE[0], WHITE[1]];
        for i in 0..5 {
            let at = |i: usize| { let a = i as f32 * TAU / 10.0; ([x + cos(a) * r, y + sin(a) * r], uv, c) };
            let m = ([x, y], uv, c);
            self.corners(0, [m, at(i * 2), at(i * 2 + 1), m, at(i * 2 + 1), at(i * 2 + 2)]);
        }
    }
    /// A round gauge whose needle shows 0 to 1.
    pub fn gauge(&mut self, [x, y]: [f32; 2], r: f32, value: f32, warn: bool) {
        self.dot([x, y], r, [0.82, 0.62, 0.29, 1.0]);
        self.dot([x, y], r * 0.84, [0.90, 0.85, 0.70, 1.0]);
        let at = |v: f32, d: f32| { let a = PI * (0.80 + 1.4 * v); [x + cos(a) * r * d, y + sin(a) * r * d] };
        for i in 0..=6 {
            let v = i as f32 / 6.0;
            self.line(at(v, 0.62), at(v, 0.80), r * 0.07, if v > 0.8 { [0.75, 0.15, 0.08, 1.0] } else { [0.25, 0.18, 0.12, 1.0] });
        }
        self.line([x, y], at(value.clamp(0.0, 1.05), 0.72), r * 0.13, if warn { [0.85, 0.12, 0.05, 1.0] } else { [0.12, 0.09, 0.07, 1.0] });
        self.dot([x, y], r * 0.16, [0.55, 0.38, 0.16, 1.0]);
    }
    pub fn bar(&mut self, a: Area, value: f32, c: Color) {
        self.fill(a, [0.03, 0.025, 0.02, 1.0]);
        let b = a.inner(self.scale.max(1.0));
        self.fill(Area::new(b.x, b.y, b.w * value.clamp(0.0, 1.0), b.h), c);
    }
    pub fn text(&mut self, l: &Letters, font: Font, [x, y]: [f32; 2], c: Color, text: &str) -> f32 {
        let mut at = x;
        let y = floor(y + 0.5);
        for ch in text.chars() {
            let g = l.glyph(font, ch);
            if ch != ' ' {
                self.sheet(0, Area::new(floor(at + 0.5) - 1.0, y, g.size[0], g.size[1]), g.uv, c, c);
            }
            at += g.step;
        }
        at - x
    }
    /// Text in lines no wider than `wide`. Returns the height.
    pub fn block(&mut self, l: &Letters, font: Font, [x, y]: [f32; 2], wide: f32, c: Color, text: &str) -> f32 {
        let (mut at, mut down) = (0.0, 0.0);
        let high = l.height[font as usize];
        for word in text.split(' ') {
            let w = l.width(font, word);
            if at > 0.0 && at + w > wide {
                (at, down) = (0.0, down + high);
            }
            self.text(l, font, [x + at, y + down], c, word);
            at += w + l.width(font, " ");
        }
        down + high
    }
    pub fn icon(&mut self, n: usize, a: Area, light: f32) {
        self.sheet(1, a, icon_place(n), [light, light, light, 1.0], [light, light, light, 1.0]);
    }
}

pub fn good_icon(good: Good) -> usize {
    good as usize
}
pub fn kind_icon(kind: Kind) -> usize {
    goods::COUNT + kind as usize
}
/// Pictures for tools, behind those of goods and buildings.
pub const TOOL_ICONS: usize = goods::COUNT + kinds::COUNT;

const ICON: usize = 128;
pub const ICON_PAGE: usize = 1024;

fn icon_place(n: usize) -> [f32; 4] {
    let k = ICON as f32 / ICON_PAGE as f32;
    let (x, y) = ((n % 8) as f32 * k, (n / 8) as f32 * k);
    [x, y, x + k, y + k]
}

/// Photograph every good, building and tool once, on the processor.
pub fn icons() -> Vec<u8> {
    let mut page = vec![0u8; ICON_PAGE * ICON_PAGE * 4];
    let mut n = 0;
    let mut add = |s: &Shape| {
        photograph(s, &mut page, n);
        n += 1;
    };
    for good in goods::ALL {
        let mut s = Shape { fine: true, ..Shape::default() };
        vehicles::piece(&mut s, good);
        add(&s);
    }
    for kind in kinds::ALL {
        let mut s = buildings::model(kind, 1, 1, false);
        buildings::moving(&mut s, kind, 1, 0.4, 0.7, 1.0);
        add(&s);
    }
    for tool in 0..8 {
        add(&tool_shape(tool));
    }
    page
}

fn tool_shape(tool: usize) -> Shape {
    use super::shape::*;
    let mut shape = Shape { fine: true, ..Shape::default() };
    let s = &mut shape;
    match tool {
        0 => {
            s.paint([0.20, 0.18, 0.17, 0.0]).block([0.0; 3], [1.0, 0.06, 1.0]);
            for i in 0..9 {
                let k = 0.40 + unit(hash(i)) * 0.15;
                s.paint([k, k * 0.95, k * 0.9, 0.0]).block([(i % 3) as f32 * 0.32 - 0.32, 0.06, (i / 3) as f32 * 0.32 - 0.32], [0.28, 0.05, 0.28]);
            }
        }
        1 | 2 => {
            s.paint([0.10, 0.09, 0.09, 0.15]).block([0.0; 3], [1.2, 0.12, 0.5]);
            s.paint(BRASS).block([0.0, 0.0, -0.28], [1.2, 0.17, 0.07]).block([0.0, 0.0, 0.28], [1.2, 0.17, 0.07]);
            if tool == 1 {
                s.within(moved([0.2, 0.12, 0.0]), |s| vehicles::piece(s, Good::Brass)).within(moved([-0.35, 0.12, 0.0]), |s| vehicles::piece(s, Good::Gear));
            } else {
                s.paint(COPPER).block([0.0, 0.0, 0.0], [0.75, 0.22, 0.75]).paint(BRASS).block([0.0, 0.42, 0.0], [0.5, 0.06, 0.5]).post([0.0, 0.2, 0.0], 0.25, 0.08, 8);
            }
        }
        3 => { s.paint(COPPER).tube([-0.6, 0.3, 0.0], [0.6, 0.3, 0.0], 0.13, 0.13, 12).paint(BRASS).tube([-0.08, 0.3, 0.0], [0.08, 0.3, 0.0], 0.18, 0.18, 12).post([0.0, 0.3, 0.0], 0.35, 0.04, 6).within(moved([0.0, 0.65, 0.0]), |s| { s.ring([0.0; 3], 0.16, 0.03, 12); }); }
        4 => {
            for x in [-0.45, 0.45] {
                s.paint(DARK_WOOD).post([x, 0.0, 0.0], 0.9, 0.05, 6).paint(PLASTER).ball([x, 0.95, 0.0], [0.09, 0.12, 0.09], 8);
            }
            s.paint([1.0, 0.85, 0.4, 1.8]).tube([-0.45, 0.95, 0.0], [0.0, 0.85, 0.0], 0.03, 0.03, 5).tube([0.0, 0.85, 0.0], [0.45, 0.95, 0.0], 0.03, 0.03, 5);
        }
        5 => {
            for i in 0..5 {
                s.paint([0.44, 0.29 + i as f32 * 0.01, 0.17, 0.0]).block([0.0, 0.1, i as f32 * 0.24 - 0.48], [1.2, 0.08, 0.22]);
            }
            s.paint(IRON).block([-0.4, -0.05, 0.0], [0.12, 0.15, 1.2]).block([0.4, -0.05, 0.0], [0.12, 0.15, 1.2]);
        }
        7 => {
            for i in 0..5 {
                s.paint(DARK_WOOD).block([i as f32 * 0.26 - 0.52, 0.0, 0.0], [0.13, 0.07, 0.95]);
            }
            for z in [-0.28, 0.28] {
                s.paint(STEEL).block([0.0, 0.07, z], [1.3, 0.05, 0.05]).block([0.0, 0.12, z], [1.3, 0.04, 0.10]);
            }
        }
        _ => {
            s.within(turned(2, 0.7), |s| { s.paint(WOOD).block([0.0, -0.5, 0.0], [0.1, 0.95, 0.1]).paint(IRON).block([0.0, 0.4, 0.0], [0.6, 0.22, 0.2]); });
        }
    }
    shape
}

fn photograph(s: &Shape, page: &mut [u8], n: usize) {
    const FINE: usize = 2;
    const W: usize = ICON * FINE;
    let m = mul(&turned(0, 0.62), &turned(1, -0.6));
    let corners: Vec<V3> = s.v.chunks_exact(FLOATS).map(|v| point(&m, [v[0], v[1], v[2]])).collect();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &corners {
        for k in 0..2 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let clear = |v: &[f32]| v[9] >= 3.0;
    let k = (W as f32 * 0.94) / (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut depth = vec![f32::MIN; W * W];
    let mut fine = vec![[0f32; 4]; W * W];
    let sun = normalize([-0.5, 0.75, 0.65]);
    let all = || corners.chunks_exact(3).zip(s.v.chunks_exact(3 * FLOATS));
    for (t, v) in all().filter(|t| !clear(t.1)).chain(all().filter(|t| clear(t.1))) {
        let p = [t[0], t[1], t[2]].map(|p| [(p[0] - mid[0]) * k + W as f32 / 2.0, W as f32 / 2.0 - (p[1] - mid[1]) * k, p[2]]);
        let edge = |a: V3, b: V3, x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
        let area = edge(p[0], p[1], p[2][0], p[2][1]);
        if area.abs() < 1e-3 {
            continue;
        }
        let limit = |v: f32| (v.max(0.0) as usize).min(W - 1);
        let span = |i: usize| (limit(p[0][i].min(p[1][i]).min(p[2][i])), limit(p[0][i].max(p[1][i]).max(p[2][i])));
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w = [edge(p[1], p[2], fx, fy) / area, edge(p[2], p[0], fx, fy) / area, edge(p[0], p[1], fx, fy) / area];
                if w.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let z = p[0][2] * w[0] + p[1][2] * w[1] + p[2][2] * w[2];
                if z <= depth[y * W + x] {
                    continue;
                }
                if !clear(v) {
                    depth[y * W + x] = z;
                }
                let normal: V3 = core::array::from_fn(|i| (0..3).map(|c| v[c * FLOATS + 3 + i] * w[c]).sum());
                let normal = normalize(direction(&m, normal));
                let light = 0.45 + 0.85 * dot(normal, sun).max(0.0);
                let metal = v[9].clamp(0.0, 1.0) * if v[9] <= 1.0 { 1.0 } else { 0.0 };
                let h = normalize(add(sun, [0.0, 0.0, 1.0]));
                let d = dot(normal, h).max(0.0);
                let d = d * d * d * d;
                let shine = d * d * d * metal * 0.7;
                let light = if v[9] > 1.0 { 1.15 } else { light };
                if clear(v) {
                    let k = v[9] - 3.0;
                    let old = fine[y * W + x];
                    fine[y * W + x] = core::array::from_fn(|i| if i < 3 { old[i] * (1.0 - k) + v[6 + i] * k * (0.6 + light * 0.4) } else { old[3].max(k) });
                    continue;
                }
                // Coal must not vanish on a dark plate.
                fine[y * W + x] = [v[6] * light + shine + 0.05, v[7] * light + shine + 0.05, v[8] * light + shine + 0.05, 1.0];
            }
        }
    }
    let (ox, oy) = (n % 8 * ICON, n / 8 * ICON);
    for y in 0..ICON {
        for x in 0..ICON {
            let mut c = [0f32; 4];
            for i in 0..FINE * FINE {
                let q = fine[(y * FINE + i / FINE) * W + x * FINE + i % FINE];
                (0..4).for_each(|k| c[k] += q[k] / (FINE * FINE) as f32);
            }
            let at = ((oy + y) * ICON_PAGE + ox + x) * 4;
            let a = c[3].max(0.01);
            for k in 0..3 {
                page[at + k] = ((c[k] / a).clamp(0.0, 1.0) * 255.0) as u8;
            }
            page[at + 3] = (c[3] * 255.0) as u8;
        }
    }
}
