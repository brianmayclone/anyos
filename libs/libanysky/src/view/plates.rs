//! Everything flat in front of the world: brass plates, text and pictures.
//! Places are pixels from the left upper corner.

use alloc::vec;
use alloc::vec::Vec;

use super::buildings;
use super::dress::{self, Part};
use super::reader_type::{Face, Type};
use super::letters::{self, Font, Letters, WHITE};
use super::shape::{Detail, Shape};
use super::vehicles;
use crate::math::*;
use crate::rules::{goods, kinds, Good, Kind};
use crate::words::t;

pub type Color = [f32; 4];
pub const INK: Color = [0.93, 0.87, 0.74, 1.0];
pub const PALE: Color = [0.70, 0.63, 0.51, 1.0];
pub const GOLD: Color = [0.98, 0.76, 0.34, 1.0];
pub const GREEN: Color = [0.45, 0.95, 0.55, 1.0];
pub const RED: Color = [1.0, 0.45, 0.32, 1.0];

/// Position 2, part of the picture 2, colour 4.
pub const FLAT: usize = 8;

/// Unscaled UVs into a separately bound texture (printed type or the sea chart).
pub(super) const FULL_PAGE: u8 = 3;

pub struct Plates {
    pub(crate) paper_hits: Vec<(usize,Area)>,
    pub(crate) reader: Option<super::reader::Reader>,
    /// Names on the newspaper machine.
    pub(crate) marks: super::reader::Marks,
    /// Vertex range printed from the sea chart texture.
    pub(super) chart: Option<core::ops::Range<usize>>,
    pub v: Vec<f32>,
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
    /// What lies in both.
    pub fn shared(&self, b: Area) -> Option<Area> {
        let (x, y) = (self.x.max(b.x), self.y.max(b.y));
        let (w, h) = ((self.x + self.w).min(b.x + b.w) - x, (self.y + self.h).min(b.y + b.h) - y);
        (w > 0.0 && h > 0.0).then_some(Area { x, y, w, h })
    }
}

impl Plates {
    pub fn new(size: [f32; 2], scale: f32) -> Plates {
        Plates { chart: None, paper_hits:Vec::new(), reader: None, marks: Default::default(), v: Vec::new(), size, scale }
    }
    pub(super) fn corners(&mut self, page: u8, p: [([f32; 2], [f32; 2], Color); 6]) {
        // Upper half: type on the left, brasswork on the right. The
        // pictures of goods, buildings and tools occupy the lower half.
        let [du, dv, su] = match page {
            0 => [0.0, 0.0, 0.5],
            1 => [0.0, 0.5, 1.0],
            FULL_PAGE => [0.0, 0.0, 1.0],
            _ => [0.5, 0.0, 0.5],
        };
        for ([x, y], [u, v], c) in p {
            self.v.extend_from_slice(&[x / self.size[0] * 2.0 - 1.0, 1.0 - y / self.size[1] * 2.0, du + u * su, dv + v * if page == FULL_PAGE { 1.0 } else { 0.5 }, c[0], c[1], c[2], c[3]]);
        }
    }
    pub(super) fn sheet(&mut self, page: u8, a: Area, uv: [f32; 4], top: Color, low: Color) {
        let c = [([a.x, a.y], [uv[0], uv[1]], top), ([a.x, a.y + a.h], [uv[0], uv[3]], low), ([a.x + a.w, a.y + a.h], [uv[2], uv[3]], low), ([a.x + a.w, a.y], [uv[2], uv[1]], top)];
        self.corners(page, [c[0], c[1], c[2], c[0], c[2], c[3]]);
    }
    /// A piece of the type case, upright or turned over.
    pub fn press(&mut self, a: Area, uv: [f32; 4], c: Color) {
        self.sheet(FULL_PAGE, a, uv, c, c);
    }
    /// A line set from the type case, `k` pixels for a point. Returns its width.
    pub fn set(&mut self, l: &Letters, face: Face, [x, y]: [f32; 2], k: f32, c: Color, text: &str) -> f32 {
        let (mut at, before) = (x, Type::bearing(face) * k);
        for ch in text.chars() {
            let g = l.case.glyph(face, ch);
            if ch != ' ' {
                self.press(Area::new(at - before, y, g.size[0] * k, g.size[1] * k), g.uv, c);
            }
            at += g.step * k;
        }
        at - x
    }
    /// Let everything since this place in the list fade, 1 leaves it as it is.
    pub fn dim(&mut self, since: usize, much: f32) {
        self.v[since..].chunks_exact_mut(FLAT).for_each(|c| c[FLAT - 1] *= much);
    }
    /// Cut off what reaches out of this area, of everything since this place in
    /// the list.
    pub fn clip(&mut self, since: usize, a: Area) {
        let x = [a.x, a.x + a.w].map(|x| x / self.size[0] * 2.0 - 1.0);
        let y = [a.y + a.h, a.y].map(|y| 1.0 - y / self.size[1] * 2.0);
        // Which number of a corner, its limit, and on which side it may be.
        let borders = [(0, x[0], 1.0), (0, x[1], -1.0), (1, y[0], 1.0), (1, y[1], -1.0)];
        let old = self.v.split_off(since);
        let (mut shape, mut cut): (Vec<[f32; FLAT]>, Vec<[f32; FLAT]>) = (Vec::new(), Vec::new());
        for three in old.chunks_exact(3 * FLAT) {
            shape.clear();
            shape.extend(three.chunks_exact(FLAT).map(|c| core::array::from_fn::<f32, FLAT, _>(|i| c[i])));
            for (i, limit, side) in borders {
                let depth = |c: &[f32; FLAT]| (c[i] - limit) * side;
                if shape.iter().all(|c| depth(c) >= 0.0) {
                    continue;
                }
                cut.clear();
                for n in 0..shape.len() {
                    let (a, b) = (shape[n], shape[(n + 1) % shape.len()]);
                    let (da, db) = (depth(&a), depth(&b));
                    if da >= 0.0 {
                        cut.push(a);
                    }
                    if (da >= 0.0) != (db >= 0.0) {
                        cut.push(core::array::from_fn(|i| mix(a[i], b[i], da / (da - db))));
                    }
                }
                core::mem::swap(&mut shape, &mut cut);
            }
            for n in 2..shape.len() {
                for c in [shape[0], shape[n - 1], shape[n]] {
                    self.v.extend_from_slice(&c);
                }
            }
        }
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
    /// A single piece of the dress, stretched over an area.
    pub fn part(&mut self, part: Part, a: Area, light: f32) {
        let p = part.place(self.scale).map(|v| v / dress::PAGE as f32);
        self.sheet(2, a, p, [light, light, light, 1.0], [light, light, light, 1.0]);
    }
    /// The same in its own size, around a middle.
    pub fn piece(&mut self, part: Part, [x, y]: [f32; 2], light: f32) {
        let [w, h] = part.size().0.map(|v| v * self.scale);
        self.part(part, Area::new(floor(x - w / 2.0), floor(y - h / 2.0), floor(w), floor(h)), light);
    }
    /// Nine pieces: the corners keep their size, borders and middle grow.
    fn stretched(&mut self, part: Part, a: Area, middle: bool) {
        let p = part.place(self.scale);
        let corner = part.size().1 * self.scale;
        let c = floor(corner.min(a.w / 2.0).min(a.h / 2.0));
        let whole = |v: f32| floor(v + 0.5);
        let (xs, ys) = ([whole(a.x), whole(a.x) + c, whole(a.x + a.w) - c, whole(a.x + a.w)], [whole(a.y), whole(a.y) + c, whole(a.y + a.h) - c, whole(a.y + a.h)]);
        let k = 1.0 / dress::PAGE as f32;
        let (us, vs) = ([p[0], p[0] + c, p[2] - c, p[2]].map(|v| v * k), [p[1], p[1] + c, p[3] - c, p[3]].map(|v| v * k));
        for i in 0..3 {
            for j in 0..3 {
                if (middle || (i, j) != (1, 1)) && xs[i + 1] > xs[i] && ys[j + 1] > ys[j] {
                    self.sheet(2, Area::new(xs[i], ys[j], xs[i + 1] - xs[i], ys[j + 1] - ys[j]), [us[i], vs[j], us[i + 1], vs[j + 1]], [1.0; 4], [1.0; 4]);
                }
            }
        }
    }
    /// Dark glass with a fine green grid, in its corner the drawing of a gear.
    pub fn glass(&mut self, a: Area) {
        let k = self.scale;
        self.fade(a, [0.070, 0.098, 0.105, 0.97], [0.042, 0.060, 0.066, 0.97]);
        let grid = [0.25, 0.85, 0.58, 0.075];
        let step = 30.0 * k;
        for i in 1..(a.w / step) as usize + 1 {
            self.fill(Area::new(floor(a.x + i as f32 * step), a.y, k.max(1.0), a.h), grid);
        }
        for i in 1..(a.h / step) as usize + 1 {
            self.fill(Area::new(a.x, floor(a.y + i as f32 * step), a.w, k.max(1.0)), grid);
        }
        let most = a.w.min(a.h);
        if most > 60.0 * k {
            // Only the quarter that lies on the glass.
            let r = (most * 0.55).min(100.0 * k);
            let p = Part::Drawing.place(k).map(|v| v / dress::PAGE as f32);
            let c = [1.0, 1.0, 1.0, 0.13];
            self.sheet(2, Area::new(a.x + a.w - r, a.y + a.h - r, r, r), [p[0], p[1], mix(p[0], p[2], 0.72), mix(p[1], p[3], 0.72)], c, c);
        }
        if a.w > 150.0 * k && a.h > 60.0 * k {
            // Light of a window falls across.
            let uv = [WHITE[0], WHITE[1]];
            let (h, c) = (a.h.min(a.w * 0.6), [0.75, 0.95, 1.0, 0.035]);
            let (l, r) = (a.x + a.w * 0.12, a.x + a.w * 0.30);
            let p = [[l + h * 0.5, a.y], [l, a.y + h], [r, a.y + h], [r + h * 0.5, a.y]].map(|p| (p, uv, c));
            self.corners(0, [p[0], p[1], p[2], p[0], p[2], p[3]]);
        }
    }
    /// Glass in a brass frame, with brackets where there is room for them.
    pub fn plate(&mut self, a: Area) {
        let k = self.scale;
        self.fill(Area::new(a.x + 3.0 * k, a.y + 4.0 * k, a.w, a.h), [0.0, 0.0, 0.0, 0.35]);
        self.glass(a.inner(3.0 * k));
        let large = a.w > 90.0 * k && a.h > 70.0 * k;
        self.stretched(if large { Part::Frame } else { Part::Thin }, a, false);
    }
    /// Dark iron without a frame, for what lies between glass and frame.
    pub fn iron(&mut self, a: Area) {
        self.fade(a, [0.165, 0.130, 0.105, 0.99], [0.105, 0.083, 0.070, 0.99]);
    }
    pub fn frame(&mut self, a: Area, large: bool) {
        self.stretched(if large { Part::Frame } else { Part::Thin }, a, false);
    }
    pub fn name(&mut self, a: Area) {
        self.stretched(Part::Name, a, true);
    }
    pub fn button(&mut self, a: Area, hot: bool, on: bool) {
        self.stretched(if on { Part::On } else if hot { Part::Hot } else { Part::Button }, a, true);
    }
    /// A square button with a picture in it.
    pub fn slot(&mut self, a: Area, hot: bool, on: bool) {
        self.stretched(if on { Part::SlotOn } else if hot { Part::SlotHot } else { Part::Slot }, a, true);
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
        self.part(Part::Dial, Area::new(x - r, y - r, 2.0 * r, 2.0 * r), 1.0);
        self.needle([x, y], r, value, warn);
    }
    pub fn needle(&mut self, [x, y]: [f32; 2], r: f32, value: f32, warn: bool) {
        let at = |v: f32, d: f32| { let a = PI * (0.75 + 1.5 * v); [x + cos(a) * r * d, y + sin(a) * r * d] };
        self.line([x, y], at(value.clamp(0.0, 1.05), 0.72), r * 0.13, if warn { [0.85, 0.12, 0.05, 1.0] } else { [0.12, 0.09, 0.07, 1.0] });
        self.dot([x, y], r * 0.16, [0.55, 0.38, 0.16, 1.0]);
    }
    pub fn bar(&mut self, a: Area, value: f32, c: Color) {
        self.fill(a, [0.03, 0.025, 0.02, 1.0]);
        let b = a.inner(self.scale.max(1.0));
        self.fill(Area::new(b.x, b.y, b.w * value.clamp(0.0, 1.0), b.h), c);
    }
    pub fn text(&mut self, l: &Letters, font: Font, [x, y]: [f32; 2], c: Color, text: &str) -> f32 {
        self.typed(l, font, [x, y], c, t(text))
    }
    /// The same letter by letter, as somebody typed it.
    pub fn typed(&mut self, l: &Letters, font: Font, [x, y]: [f32; 2], c: Color, text: &str) -> f32 {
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
        for word in t(text).split(' ') {
            let w = l.wide(font, word);
            if at > 0.0 && at + w > wide {
                (at, down) = (0.0, down + high);
            }
            at += self.typed(l, font, [x + at, y + down], c, word) + l.width(font, " ");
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

const ICON: usize = 112;
/// Pictures in a row, and width and height of them all.
const ROW: usize = 18;
pub const ICON_PAGE: [usize; 2] = [2048, 1024];

fn icon_place(n: usize) -> [f32; 4] {
    let [w, h] = ICON_PAGE.map(|side| ICON as f32 / side as f32);
    let (x, y) = ((n % ROW) as f32 * w, (n / ROW) as f32 * h);
    [x, y, x + w, y + h]
}

pub(super) const ATLAS: [i32; 2] = [ICON_PAGE[0] as i32; 2];

/// A single drawing in painter's order, without changing the sampler
/// between a piece of brass and the words written on it.
pub(super) fn atlas(letters: &mut Letters, icons: &[u8]) -> Vec<u8> {
    let mut page = Vec::with_capacity(ICON_PAGE[0] * ICON_PAGE[0] * 4);
    let row = letters::PAGE * 4;
    let dress = dress::page(letters.scale);
    for (mask, metal) in letters.pixels.chunks_exact(row).zip(dress.chunks_exact(row)) {
        for p in mask.chunks_exact(4) {
            page.extend_from_slice(&[255, 255, 255, p[0]]);
        }
        page.extend_from_slice(metal);
    }
    letters.pixels = Vec::new();
    page.extend_from_slice(icons);
    page
}

/// Photograph every good, building and tool once, on the processor.
pub fn icons() -> Vec<u8> {
    let mut page = vec![0u8; ICON_PAGE[0] * ICON_PAGE[1] * 4];
    let mut n = 0;
    let mut add = |s: &Shape| {
        photograph(s, &mut page, n);
        n += 1;
    };
    for good in goods::ALL {
        let mut s = Shape::new(Detail::BEST);
        vehicles::piece(&mut s, good);
        add(&s);
    }
    for kind in kinds::ALL {
        let mut s = buildings::model(kind, 1, 1, Detail { fine: false, dot: 0.0 });
        buildings::moving(&mut s, kind, 1, 0.4, 0.7, 1.0);
        add(&s);
    }
    for tool in 0..25 {
        add(&tool_shape(tool));
    }
    page
}

fn tool_shape(tool: usize) -> Shape {
    use super::ground::pylons::{station, tower};
    use super::shape::*;
    use crate::rules::island::{HIGH, MEDIUM};
    let mut shape = Shape::new(Detail::BEST);
    let s = &mut shape;
    match tool {
        0 | 8 => {
            s.paint([0.20, 0.18, 0.17, 0.0]).block([0.0; 3], [1.0, 0.06, 1.0]);
            for i in 0..9 {
                let k = 0.40 + unit(hash(i)) * 0.15;
                s.paint([k, k * 0.95, k * 0.9, 0.0]).block([(i % 3) as f32 * 0.32 - 0.32, 0.06, (i / 3) as f32 * 0.32 - 0.32], [0.28, 0.05, 0.28]);
            }
            if tool == 8 {
                s.paint(COPPER).tube([-0.60, -0.11, 0.0], [0.60, -0.11, 0.0], 0.14, 0.14, 12);
                s.paint(BRASS).post([0.0, 0.08, 0.0], 0.05, 0.22, 10);
            }
        }
        9 => tower(s, HIGH),
        10 => tower(s, 0),
        11 => tower(s, MEDIUM),
        12 => station(s, MEDIUM),
        13 => station(s, HIGH),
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
        14..=17 => {
            // Ground before and after: level, ramp, higher, lower.
            const EARTH: Paint = [0.36, 0.27, 0.19, 0.0];
            const TURF: Paint = [0.33, 0.38, 0.20, 0.0];
            let step = |s: &mut Shape, x: f32, h: f32| { s.paint(EARTH).block([x, 0.0, 0.0], [0.42, h, 0.95]).paint(TURF).block([x, h, 0.0], [0.42, 0.06, 0.95]); };
            let heights = [[0.28, 0.28, 0.28], [0.12, 0.34, 0.56], [0.14, 0.52, 0.14], [0.50, 0.14, 0.50]][tool - 14];
            for (i, h) in heights.into_iter().enumerate() {
                step(s, i as f32 * 0.42 - 0.42, h);
            }
            s.paint(BRASS);
            if tool == 14 {
                s.block([0.0, 0.52, 0.0], [1.25, 0.09, 0.14]).paint([0.35, 0.95, 0.5, 1.6]).ball([0.0, 0.60, 0.0], [0.12, 0.07, 0.08], 8);
            } else {
                let (from, to) = [([-0.45, 0.55, 0.0], [0.30, 0.95, 0.0]), ([0.0, 0.62, 0.0], [0.0, 0.95, 0.0]), ([0.0, 0.95, 0.0], [0.0, 0.55, 0.0])][tool - 15];
                let d = normalize(sub(to, from));
                s.tube(from, to, 0.05, 0.05, 8).tube(to, add(to, scale(d, 0.26)), 0.15, 0.0, 10);
            }
        }
        18 => {
            s.paint([0.36, 0.27, 0.19, 0.0]).block([0.0, 0.0, -0.36], [1.2, 0.35, 0.34]).block([0.0, 0.0, 0.36], [1.2, 0.35, 0.34]);
            s.paint([0.33, 0.38, 0.20, 0.0]).block([0.0, 0.35, -0.36], [1.2, 0.06, 0.34]).block([0.0, 0.35, 0.36], [1.2, 0.06, 0.34]);
            s.paint([0.20, 0.45, 0.55, 0.7]).block([0.0, 0.0, 0.0], [1.2, 0.22, 0.4]);
        }
        19 => {
            for z in [-0.25, 0.25] {
                s.paint(STEEL).tube([-0.65, 0.05, z], [0.60, 0.75, z], 0.04, 0.04, 6);
            }
            for i in 0..5 {
                let k = i as f32 / 4.0;
                s.paint(DARK_WOOD).block([mix(-0.55, 0.5, k), mix(0.04, 0.63, k), 0.0], [0.09, 0.07, 0.75]);
            }
            s.paint(WOOD).block([-0.05, 0.42, 0.0], [0.5, 0.06, 0.55]).paint(BRASS).block([-0.05, 0.48, 0.0], [0.34, 0.24, 0.36]);
            s.within(moved([0.62, 0.95, 0.0]), |s| { s.paint(IRON).wheel(0.24, 0.10, 6); });
        }
        20 => {
            s.paint(STONE).block([0.0, 0.62, 0.0], [1.35, 0.12, 0.5]);
            s.paint(BRICK);
            for x in [-0.55, 0.0, 0.55] {
                s.block([x, 0.0, 0.0], [0.16, 0.62, 0.42]);
            }
            for x in [-0.275, 0.275] {
                s.block([x, 0.50, 0.0], [0.42, 0.12, 0.42]).block([x - 0.16, 0.38, 0.0], [0.10, 0.12, 0.42]).block([x + 0.16, 0.38, 0.0], [0.10, 0.12, 0.42]);
            }
            s.paint(IRON).block([0.0, 0.86, 0.23], [1.35, 0.04, 0.04]).block([-0.5, 0.74, 0.23], [0.04, 0.12, 0.04]).block([0.0, 0.74, 0.23], [0.04, 0.12, 0.04]).block([0.5, 0.74, 0.23], [0.04, 0.12, 0.04]);
        }
        21 => {
            s.paint([0.40, 0.38, 0.34, 0.0]).ball([0.0, 0.1, -0.25], [0.72, 0.75, 0.45], 10);
            s.within(turned(0, PI / 2.0), |s| { s.paint(STONE).ring([0.0, 0.25, -0.35], 0.36, 0.09, 16); });
            s.paint([0.02, 0.02, 0.02, 0.0]).tube([0.0, 0.35, 0.10], [0.0, 0.35, 0.27], 0.34, 0.34, 16);
        }
        22 | 23 => {
            // Turf on a wall at the rim, and what comes or goes there.
            s.paint(STONE).of(super::skin::ASHLAR).block([-0.20, 0.0, 0.0], [0.85, 0.50, 0.95]);
            s.paint([0.33, 0.38, 0.20, 0.0]).of(super::skin::PLAIN).block([-0.20, 0.50, 0.0], [0.89, 0.07, 0.99]);
            s.paint([0.44, 0.42, 0.39, 0.0]).of(super::skin::ASHLAR).block([0.50, if tool == 22 { 0.0 } else { -0.28 }, 0.18], [0.36, 0.24, 0.40]);
            s.paint(BRASS).of(super::skin::PLAIN);
            let (from, to) = if tool == 22 { ([-0.45, 0.85, 0.0], [0.38, 0.85, 0.0]) } else { ([0.55, 0.85, 0.0], [-0.28, 0.85, 0.0]) };
            let d = normalize(sub(to, from));
            s.tube(from, to, 0.05, 0.05, 8).tube(to, add(to, scale(d, 0.26)), 0.15, 0.0, 10);
        }
        24 => {
            // A forked rod over a drop of water.
            s.paint(WOOD).tube([-0.50, 0.85, 0.25], [0.10, 0.62, 0.0], 0.05, 0.05, 8).tube([-0.50, 0.85, -0.25], [0.10, 0.62, 0.0], 0.05, 0.05, 8).tube([0.10, 0.62, 0.0], [0.60, 0.42, 0.0], 0.05, 0.03, 8);
            s.paint([0.25, 0.65, 0.95, 0.9]).ball([0.45, 0.02, 0.0], [0.22, 0.20, 0.22], 12).tube([0.45, 0.12, 0.0], [0.45, 0.36, 0.0], 0.17, 0.0, 12);
            s.paint([0.36, 0.27, 0.19, 0.0]).block([0.0, -0.32, 0.0], [1.3, 0.12, 0.8]);
        }
        _ => {
            s.within(turned(2, 0.7), |s| { s.paint(WOOD).block([0.0, -0.5, 0.0], [0.1, 0.95, 0.1]).paint(IRON).block([0.0, 0.4, 0.0], [0.6, 0.22, 0.2]); });
        }
    }
    shape
}

fn photograph(s: &Shape, page: &mut [u8], n: usize) {
    let picture = super::photo::take(s, &mul(&turned(0, 0.62), &turned(1, -0.6)), [ICON; 2], 2, 0.94);
    let (ox, oy) = (n % ROW * ICON, n / ROW * ICON);
    for (i, c) in picture.iter().enumerate() {
        let at = ((oy + i / ICON) * ICON_PAGE[0] + ox + i % ICON) * 4;
        page[at..at + 4].copy_from_slice(&c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
    }
}
