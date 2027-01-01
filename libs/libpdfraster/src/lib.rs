//! Draws the commands of `libpdf` into pixels.
//!
//! Pixels are `0xAARRGGBB` with colours multiplied by alpha, so an opaque
//! surface is what a canvas shows. The caller fills it with the colour of the
//! paper first. The crate has no unsafe code and takes any list of commands.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod blend;
mod fill;
mod picture;
mod stroke;

use alloc::{rc::Rc, vec, vec::Vec};
use fill::{Cover, Lines};
use libpdf::draw::{at, inverse, join, moved};
use libpdf::{root, Command, Path, Segment};

/// Groups inside each other that get a surface of their own.
const LAYERS: usize = 8;
/// States inside each other within which masks are still drawn.
const DEEP: usize = 64;

/// Left, top, right and bottom in pixels; right and bottom are outside.
pub type Area = [i32; 4];

pub fn floor(v: f64) -> i32 {
    let v = v.clamp(-1e9, 1e9);
    let whole = v as i32;
    whole - (whole as f64 > v) as i32
}
pub fn ceil(v: f64) -> i32 {
    -floor(-v)
}

/// The matrix that shows a page in `width` x `height` pixels: from the
/// coordinates of the page, which grow upwards, to pixels.
pub fn view(page: &libpdf::Page, rotation: u32, width: f64, height: f64) -> [f64; 6] {
    let [l, b, r, t] = page.crop;
    let (w, h) = (r - l, t - b);
    let turned = match rotation % 360 {
        90 => [0., 1. / w, 1. / h, 0., -b / h, -l / w],
        180 => [-1. / w, 0., 0., 1. / h, r / w, -b / h],
        270 => [0., -1. / w, -1. / h, 0., t / h, r / w],
        _ => [1. / w, 0., 0., -1. / h, -l / w, t / h],
    };
    join(turned, [width, 0., 0., height, 0., 0.])
}

pub struct Surface<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
}

/// Where something may be drawn. Without a mask the whole area counts.
#[derive(Clone)]
struct Clip {
    area: Area,
    mask: Option<Rc<Cover>>,
}
impl Clip {
    fn at(&self, x: i32, y: i32) -> u32 {
        self.mask.as_ref().map_or(255, |m| m.get(x, y) as u32)
    }
}

#[derive(Clone)]
struct State {
    m: [f64; 6],
    pen: stroke::Pen,
    fill: [f64; 3],
    stroke: [f64; 3],
    fill_alpha: f64,
    stroke_alpha: f64,
    blend: u8,
    clip: Clip,
    /// How much is seen of each pixel.
    soft: Option<Rc<Cover>>,
}

/// A group on a surface of its own.
struct Layer {
    pixels: Option<Vec<u32>>,
    alpha: f64,
    blend: u8,
    clip: Clip,
    soft: Option<Rc<Cover>>,
}

struct Painter {
    width: i32,
    s: State,
    saved: Vec<State>,
    layers: Vec<Layer>,
    lines: Lines,
}

pub fn paint(commands: &[Command], view: [f64; 6], surface: &mut Surface) {
    paint_part(commands, view, surface, [0, 0, surface.width as i32, surface.height as i32]);
}

/// The same for a part of the surface; the rest stays as it is.
pub fn paint_part(commands: &[Command], view: [f64; 6], surface: &mut Surface, area: Area) {
    let (width, height) = (surface.width as i32, surface.height as i32);
    if surface.pixels.len() < surface.width.saturating_mul(surface.height) || view.iter().any(|v| !v.is_finite()) {
        return;
    }
    let area = cut(area, [0, 0, width, height]);
    let state = State {
        m: view,
        pen: stroke::Pen { width: 1., cap: 0, join: 0, miter: 10., phase: 0., dashes: Vec::new() },
        fill: [0.; 3],
        stroke: [0.; 3],
        fill_alpha: 1.,
        stroke_alpha: 1.,
        blend: 0,
        clip: Clip { area, mask: None },
        soft: None,
    };
    let mut p = Painter { width, s: state, saved: Vec::new(), layers: Vec::new(), lines: Lines::default() };
    for command in commands {
        p.draw(command, surface.pixels);
    }
    while !p.layers.is_empty() {
        p.end_group(surface.pixels);
    }
}

fn cut(a: Area, b: Area) -> Area {
    let l = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    [l[0], l[1], l[2].max(l[0]), l[3].max(l[1])]
}
fn is_empty(a: Area) -> bool {
    a[0] >= a[2] || a[1] >= a[3]
}

/// What a shape is filled with.
enum Ink<'a> {
    Even([f64; 3]),
    /// Colour and alpha for a pixel.
    Each(&'a dyn Fn(i32, i32) -> Option<[u32; 4]>),
}

impl Painter {
    fn draw(&mut self, command: &Command, base: &mut [u32]) {
        match command {
            Command::Save => self.saved.push(self.s.clone()),
            Command::Restore => {
                if let Some(old) = self.saved.pop() {
                    self.s = old;
                }
            }
            Command::Transform(m) => self.s.m = join(*m, self.s.m),
            Command::LineWidth(v) => self.s.pen.width = *v,
            Command::LineCap(v) => self.s.pen.cap = *v,
            Command::LineJoin(v) => self.s.pen.join = *v,
            Command::MiterLimit(v) => self.s.pen.miter = *v,
            Command::Dash(phase, lengths) => (self.s.pen.phase, self.s.pen.dashes) = (*phase, lengths.clone()),
            Command::FillColour(c) => self.s.fill = *c,
            Command::StrokeColour(c) => self.s.stroke = *c,
            Command::FillAlpha(v) => self.s.fill_alpha = *v,
            Command::StrokeAlpha(v) => self.s.stroke_alpha = *v,
            Command::Blend(v) => self.s.blend = *v,
            Command::Fill { path, even_odd } => self.fill(path, *even_odd, base),
            Command::Stroke(path) => self.stroke(path, base),
            Command::FillStroke { path, even_odd } => {
                self.fill(path, *even_odd, base);
                self.stroke(path, base);
            }
            Command::Clip { path, even_odd } => self.clip(path, *even_odd),
            Command::Linear { points: [a, b], extend, colours } => {
                let d = [b[0] - a[0], b[1] - a[1]];
                let length = d[0] * d[0] + d[1] * d[1];
                let (a, extend) = (*a, *extend);
                self.shade(colours, base, |p| {
                    let t = if length > 0. { ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length } else { 0. };
                    ((t >= 0. || extend[0]) && (t <= 1. || extend[1])).then_some(t)
                });
            }
            Command::Radial { circles: [a, b], extend, colours } => {
                let (a, b, extend) = (*a, *b, *extend);
                self.shade(colours, base, |p| radial(a, b, extend, p));
            }
            Command::Picture(picture) => self.picture(picture, base),
            Command::BeginGroup => {
                let plain = self.s.fill_alpha >= 1. && self.s.blend == 0 && self.s.soft.is_none();
                let own = !plain && self.layers.iter().filter(|l| l.pixels.is_some()).count() < LAYERS;
                self.layers.push(Layer {
                    pixels: own.then(|| vec![0; base.len()]),
                    alpha: self.s.fill_alpha,
                    blend: self.s.blend,
                    clip: self.s.clip.clone(),
                    soft: self.s.soft.clone().filter(|_| own),
                });
                if own {
                    self.s.soft = None;
                }
                (self.s.fill_alpha, self.s.stroke_alpha, self.s.blend) = (1., 1., 0);
            }
            Command::EndGroup => self.end_group(base),
            Command::Mask(None) => self.s.soft = None,
            Command::Mask(Some(mask)) => self.mask(mask, base.len()),
        }
    }

    fn mask(&mut self, mask: &libpdf::Mask, size: usize) {
        let (area, width) = (self.s.clip.area, self.width as usize);
        if self.saved.len() > DEEP || is_empty(area) {
            return;
        }
        let mut pixels = vec![if mask.bright { let v = (mask.below.clamp(0., 1.) * 255.) as u32; 0xff00_0000 | v * 0x10101 } else { 0 }; size];
        let mut surface = Surface { pixels: &mut pixels, width, height: size / width.max(1) };
        paint_part(&mask.commands, self.s.m, &mut surface, area);
        let mut soft = Cover::new(area);
        for y in area[1]..area[3] {
            for x in area[0]..area[2] {
                let p = pixels[y as usize * width + x as usize];
                let light = ((p >> 16 & 255) * 77 + (p >> 8 & 255) * 151 + (p & 255) * 28) >> 8;
                soft.set(x, y, if mask.bright { light } else { p >> 24 } as u8);
            }
        }
        self.s.soft = Some(Rc::new(soft));
    }

    fn end_group(&mut self, base: &mut [u32]) {
        let Some(layer) = self.layers.pop() else { return };
        let Some(pixels) = layer.pixels else { return };
        let alpha = (layer.alpha * 255. + 0.5) as u32;
        let width = self.width as usize;
        let below = self.surface(base);
        let [l, t, r, b] = layer.clip.area;
        for y in t..b {
            for x in l..r {
                let i = y as usize * width + x as usize;
                if pixels[i] != 0 {
                    // The clip has counted for every shape inside already.
                    let alpha = layer.soft.as_ref().map_or(alpha, |s| blend::times(alpha, s.get(x, y) as u32));
                    below[i] = blend::over(below[i], pixels[i], alpha, layer.blend);
                }
            }
        }
    }

    /// The pixels that are drawn to: the innermost group with some of its own.
    fn surface<'b>(&'b mut self, base: &'b mut [u32]) -> &'b mut [u32] {
        self.layers.iter_mut().rev().find_map(|l| l.pixels.as_mut()).map_or(base, |p| p.as_mut_slice())
    }

    fn fill(&mut self, path: &Path, even_odd: bool, base: &mut [u32]) {
        let mut lines = core::mem::take(&mut self.lines);
        lines.clear();
        lines.add(path, self.s.m);
        let (ink, alpha) = (Ink::Even(self.s.fill), self.s.fill_alpha);
        self.put(&mut lines, even_odd, ink, alpha, base);
        self.lines = lines;
    }
    fn stroke(&mut self, path: &Path, base: &mut [u32]) {
        let mut lines = core::mem::take(&mut self.lines);
        lines.clear();
        stroke::outline(path, &self.s.pen, self.s.m, &mut lines);
        let (ink, alpha) = (Ink::Even(self.s.stroke), self.s.stroke_alpha);
        self.put(&mut lines, false, ink, alpha, base);
        self.lines = lines;
    }

    fn put(&mut self, lines: &mut Lines, even_odd: bool, ink: Ink, alpha: f64, base: &mut [u32]) {
        let clip = self.s.clip.clone();
        let area = cut(lines.area(), clip.area);
        if is_empty(area) || alpha <= 0. {
            return;
        }
        let (width, mode) = (self.width as usize, self.s.blend);
        let alpha = (alpha * 255. + 0.5) as u32;
        let soft = self.s.soft.clone();
        let to = self.surface(base);
        let even = match &ink {
            Ink::Even(c) => c.map(|v| (v.clamp(0., 1.) * 255. + 0.5) as u32),
            _ => [0; 3],
        };
        lines.cover(area, even_odd, |x, y, amount| {
            let amount = blend::times(amount as u32, clip.at(x, y));
            let amount = soft.as_ref().map_or(amount, |s| blend::times(amount, s.get(x, y) as u32));
            if amount == 0 {
                return;
            }
            let colour = match &ink {
                Ink::Even(_) => Some([even[0], even[1], even[2], 255]),
                Ink::Each(f) => f(x, y),
            };
            if let Some([r, g, b, a]) = colour {
                let i = y as usize * width + x as usize;
                to[i] = blend::over(to[i], blend::pack([r, g, b], a), blend::times(amount, alpha), mode);
            }
        });
    }

    fn clip(&mut self, path: &Path, even_odd: bool) {
        if let Some(area) = pixel_box(path, self.s.m) {
            self.s.clip.area = cut(self.s.clip.area, area);
            return;
        }
        let mut lines = core::mem::take(&mut self.lines);
        lines.clear();
        lines.add(path, self.s.m);
        let area = cut(lines.area(), self.s.clip.area);
        let mut mask = Cover::new(area);
        let old = self.s.clip.clone();
        if !is_empty(area) {
            lines.cover(area, even_odd, |x, y, amount| mask.set(x, y, blend::times(amount as u32, old.at(x, y)) as u8));
        }
        self.s.clip = Clip { area, mask: Some(Rc::new(mask)) };
        self.lines = lines;
    }

    /// Fills the clip with a gradient. `place` gives the part of the way, if any.
    fn shade(&mut self, colours: &[[f64; 3]], base: &mut [u32], place: impl Fn([f64; 2]) -> Option<f64>) {
        let (Some(back), false) = (inverse(self.s.m), colours.is_empty()) else { return };
        let area = self.s.clip.area;
        let most = colours.len() - 1;
        let table: Vec<[u32; 3]> = (0..=255usize).map(|i| {
            let t = i as f64 / 255. * most as f64;
            let n = (t as usize).min(most);
            let (a, b, part) = (colours[n], colours[(n + 1).min(most)], t - n as f64);
            core::array::from_fn(|k| ((a[k] + (b[k] - a[k]) * part).clamp(0., 1.) * 255. + 0.5) as u32)
        }).collect();
        let colour = |x: i32, y: i32| {
            let t = place(at(back, [x as f64 + 0.5, y as f64 + 0.5]))?;
            let [r, g, b] = table[(t.clamp(0., 1.) * 255. + 0.5) as usize];
            Some([r, g, b, 255])
        };
        let mut lines = core::mem::take(&mut self.lines);
        lines.clear();
        lines.add_area(area);
        let alpha = self.s.fill_alpha;
        self.put(&mut lines, false, Ink::Each(&colour), alpha, base);
        self.lines = lines;
    }

    fn picture(&mut self, picture: &libpdf::Picture, base: &mut [u32]) {
        let m = self.s.m;
        let area = cut(picture::area(m), self.s.clip.area);
        if is_empty(area) {
            return;
        }
        let Some(sampler) = picture::Sampler::new(picture, m) else { return };
        let ink = self.s.fill.map(|v| (v.clamp(0., 1.) * 255. + 0.5) as u32);
        let stencil = picture.stencil;
        let colour = |x: i32, y: i32| {
            let c = sampler.colour(x, y)?;
            Some(if stencil { [ink[0], ink[1], ink[2], c[3]] } else { c })
        };
        let mut lines = core::mem::take(&mut self.lines);
        lines.clear();
        if m[1].abs() + m[2].abs() < 1e-6 || m[0].abs() + m[3].abs() < 1e-6 {
            // Whole pixels, so that strips of a picture leave no lines between them.
            lines.add_area(area);
        } else {
            let square = vec![Segment::Move([0., 0.]), Segment::Line([1., 0.]), Segment::Line([1., 1.]), Segment::Line([0., 1.]), Segment::Close];
            lines.add(&square, m);
        }
        let alpha = self.s.fill_alpha;
        self.put(&mut lines, false, Ink::Each(&colour), alpha, base);
        self.lines = lines;
    }
}

/// The box of a path that is a rectangle with edges close to those of pixels.
fn pixel_box(path: &Path, m: [f64; 6]) -> Option<Area> {
    let path = moved(path, m);
    let mut points = Vec::with_capacity(5);
    for s in &path {
        match s {
            Segment::Move(_) if !points.is_empty() => return None,
            Segment::Move(p) | Segment::Line(p) => points.push(*p),
            Segment::Close => {}
            Segment::Curve(_) => return None,
        }
    }
    if points.len() == 5 && points[0] == points[4] {
        points.pop();
    }
    let [a, b, c, d] = points[..] else { return None };
    let same = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let upright = same(a[1], b[1]) && same(b[0], c[0]) && same(c[1], d[1]) && same(d[0], a[0]);
    let lying = same(a[0], b[0]) && same(b[1], c[1]) && same(c[0], d[0]) && same(d[1], a[1]);
    // A clip that cuts through pixels takes them whole.
    (upright || lying).then(|| [
        floor(a[0].min(c[0]) + 0.02), floor(a[1].min(c[1]) + 0.02),
        ceil(a[0].max(c[0]) - 0.02), ceil(a[1].max(c[1]) - 0.02),
    ])
}

/// The larger place between two circles whose circle goes through the point.
fn radial(a: [f64; 3], b: [f64; 3], extend: [bool; 2], p: [f64; 2]) -> Option<f64> {
    let (dx, dy, dr) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    let (px, py) = (p[0] - a[0], p[1] - a[1]);
    let q = dx * dx + dy * dy - dr * dr;
    let half = px * dx + py * dy + a[2] * dr;
    let c = px * px + py * py - a[2] * a[2];
    let fits = |t: f64| (t.is_finite() && a[2] + t * dr >= 0. && (t >= 0. || extend[0]) && (t <= 1. || extend[1])).then_some(t);
    if q.abs() < 1e-9 {
        return fits(c / (2. * half));
    }
    let under = half * half - q * c;
    if under < 0. {
        return None;
    }
    let r = root(under);
    let (s, t) = ((half + r) / q, (half - r) / q);
    fits(s.max(t)).or_else(|| fits(s.min(t)))
}
