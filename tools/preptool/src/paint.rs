//! Drawing in logical pixels: shapes, text and pictures. No toolkit and no
//! graphics driver is needed.
use ab_glyph::{Font, FontRef, GlyphId, ScaleFont};
use resvg::usvg;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Light,
    Regular,
    Bold,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
impl Area {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn grow(&self, n: f32) -> Self {
        area(self.x - n, self.y - n, self.w + 2.0 * n, self.h + 2.0 * n)
    }
}

struct Glyph {
    left: i32,
    top: i32,
    width: usize,
    cover: Vec<u8>,
}
type Key = (Face, GlyphId, u32, u8);
/// Fonts and everything that is worth keeping between two pictures
pub struct Shop {
    fonts: [FontRef<'static>; 3],
    glyphs: RefCell<HashMap<Key, Rc<Glyph>>>,
    pictures: RefCell<HashMap<(usize, u32, u32), Rc<Pixmap>>>,
}
impl Shop {
    pub fn new() -> Self {
        let font = |b: &'static [u8]| FontRef::try_from_slice(b).expect("font");
        Self {
            fonts: [
                font(include_bytes!("../../../sysroot/System/fonts/inter-light.ttf")),
                font(include_bytes!("../../../sysroot/System/fonts/inter-regular.ttf")),
                font(include_bytes!("../../../sysroot/System/fonts/inter-bold.ttf")),
            ],
            glyphs: Default::default(),
            pictures: Default::default(),
        }
    }
    fn glyph(&self, face: Face, id: GlyphId, size: f32, sub: u8) -> Rc<Glyph> {
        let key = (face, id, size.to_bits(), sub);
        if let Some(g) = self.glyphs.borrow().get(&key) {
            return g.clone();
        }
        let glyph = id.with_scale_and_position(size, ab_glyph::point(sub as f32 / 4.0, 0.0));
        let made = self.fonts[face as usize].outline_glyph(glyph).map_or(Glyph { left: 0, top: 0, width: 0, cover: Vec::new() }, |o| {
            let b = o.px_bounds();
            let (width, height) = (b.width() as usize, b.height() as usize);
            let mut cover = vec![0; width * height];
            o.draw(|x, y, c| cover[y as usize * width + x as usize] = (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            Glyph { left: b.min.x as i32, top: b.min.y as i32, width, cover }
        });
        let made = Rc::new(made);
        self.glyphs.borrow_mut().insert(key, made.clone());
        made
    }
    pub fn picture(&self, svg: &'static str, w: u32, h: u32) -> Rc<Pixmap> {
        let key = (svg.as_ptr() as usize, w, h);
        if let Some(p) = self.pictures.borrow().get(&key) {
            return p.clone();
        }
        let mut map = Pixmap::new(w.max(1), h.max(1)).unwrap();
        if let Ok(tree) = usvg::Tree::from_str(svg, &usvg::Options::default()) {
            // Fill the area and cut what is too much.
            let scale = (w as f32 / tree.size().width()).max(h as f32 / tree.size().height());
            let (x, y) = ((w as f32 - tree.size().width() * scale) / 2.0, (h as f32 - tree.size().height() * scale) / 2.0);
            resvg::render(&tree, Transform::from_row(scale, 0.0, 0.0, scale, x, y), &mut map.as_mut());
        }
        let map = Rc::new(map);
        self.pictures.borrow_mut().insert(key, map.clone());
        map
    }
}

fn color(c: u32) -> Color {
    Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8)
}
fn rounded(a: Area, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(a.w / 2.0).min(a.h / 2.0);
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(a.x, a.y, a.w, a.h)?));
    }
    let (x, y, w, h, k) = (a.x, a.y, a.x + a.w, a.y + a.h, r * 0.4477);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(w - r, y);
    p.cubic_to(w - k, y, w, y + k, w, y + r);
    p.line_to(w, h - r);
    p.cubic_to(w, h - k, w - k, h, w - r, h);
    p.line_to(x + r, h);
    p.cubic_to(x + k, h, x, h - k, x, h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish()
}

pub struct Canvas<'a> {
    pub map: Pixmap,
    pub scale: f32,
    pub shop: &'a Shop,
    /// What was written and where its middle is, for screen readers
    pub words: Vec<((f32, f32), String)>,
    pub quiet: bool,
}
impl<'a> Canvas<'a> {
    pub fn new(shop: &'a Shop, w: f32, h: f32, scale: f32) -> Self {
        let n = |v: f32| (v * scale).round().max(1.0) as u32;
        Self { map: Pixmap::new(n(w), n(h)).unwrap(), scale, shop, words: Vec::new(), quiet: false }
    }
    /// A picture as plain RGBA
    pub fn icon(shop: &Shop, svg: &'static str, size: u32) -> Vec<u8> {
        let map = shop.picture(svg, size, size);
        map.pixels().iter().map(|p| p.demultiply()).flat_map(|p| [p.red(), p.green(), p.blue(), p.alpha()]).collect()
    }
    fn to(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }
    pub fn fill(&mut self, a: Area, r: f32, c: u32) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(color(c));
        if let Some(p) = rounded(a, r) {
            self.map.fill_path(&p, &paint, FillRule::Winding, self.to(), None);
        }
    }
    pub fn frame(&mut self, a: Area, r: f32, width: f32, c: u32) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(color(c));
        if let Some(p) = rounded(a.grow(-width / 2.0), r - width / 2.0) {
            self.map.stroke_path(&p, &paint, &Stroke { width, ..Default::default() }, self.to(), None);
        }
    }
    /// Connected lines with round ends
    pub fn line(&mut self, points: &[(f32, f32)], width: f32, c: u32) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(color(c));
        let mut p = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 { p.move_to(*x, *y) } else { p.line_to(*x, *y) }
        }
        let stroke = Stroke { width, line_cap: LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        if let Some(p) = p.finish() {
            self.map.stroke_path(&p, &paint, &stroke, self.to(), None);
        }
    }
    /// Part of a circle, clockwise from the top. Both in turns.
    pub fn arc(&mut self, x: f32, y: f32, r: f32, from: f32, length: f32, width: f32, c: u32) {
        let steps = (length.abs() * 120.0).ceil().max(1.0) as usize;
        let at = |i: usize| {
            let turn = (from + length * i as f32 / steps as f32) * std::f32::consts::TAU;
            (x + r * turn.sin(), y - r * turn.cos())
        };
        self.line(&(0..=steps).map(at).collect::<Vec<_>>(), width, c);
    }
    pub fn picture(&mut self, svg: &'static str, a: Area) {
        let n = |v: f32| (v * self.scale).round() as u32;
        let map = self.shop.picture(svg, n(a.w), n(a.h));
        let (x, y) = ((a.x * self.scale).round() as i32, (a.y * self.scale).round() as i32);
        self.map.draw_pixmap(x, y, map.as_ref().as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    /// Draw another surface at a place.
    pub fn put(&mut self, other: &Pixmap, x: f32, y: f32, opacity: f32) {
        let paint = PixmapPaint { opacity, ..Default::default() };
        self.map.draw_pixmap((x * self.scale).round() as i32, (y * self.scale).round() as i32, other.as_ref(), &paint, Transform::identity(), None);
    }

    /// The size of a font is its em square, as in anyOS.
    fn size(&self, face: Face, size: f32) -> f32 {
        let f = &self.shop.fonts[face as usize];
        size * self.scale * f.height_unscaled() / f.units_per_em().unwrap_or(2048.0)
    }
    pub fn width(&self, text: &str, face: Face, size: f32) -> f32 {
        let f = self.shop.fonts[face as usize].as_scaled(self.size(face, size));
        text.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>() / self.scale
    }
    /// One line. `y` is the middle of the small letters' line box.
    pub fn text(&mut self, text: &str, x: f32, y: f32, face: Face, size: f32, align: Align, c: u32) {
        if !self.quiet {
            let half = self.width(text, face, size) / 2.0;
            let middle = if align == Align::Center { x } else if align == Align::Left { x + half } else { x - half };
            self.words.push(((middle, y), text.into()));
        }
        let px = self.size(face, size);
        let font = self.shop.fonts[face as usize].as_scaled(px);
        let shift = match align {
            Align::Left => 0.0,
            Align::Center => self.width(text, face, size) / 2.0,
            Align::Right => self.width(text, face, size),
        };
        let mut pen = (x - shift) * self.scale;
        // Capital letters stand in the middle.
        let base = (y * self.scale + size * self.scale * 0.727 / 2.0).round() as i32;
        let (w, h) = (self.map.width() as i32, self.map.height() as i32);
        let rgba = [(c >> 16) & 255, (c >> 8) & 255, c & 255, c >> 24];
        for ch in text.chars() {
            let id = font.glyph_id(ch);
            let quarter = ((pen - pen.floor()) * 4.0) as u8;
            let g = self.shop.glyph(face, id, px, quarter);
            let (gx, gy) = (pen.floor() as i32 + g.left, base + g.top);
            let data = self.map.data_mut();
            for (i, cover) in g.cover.iter().enumerate().filter(|(_, c)| **c != 0) {
                let (px, py) = (gx + (i % g.width) as i32, gy + (i / g.width) as i32);
                if px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let a = u32::from(*cover) * rgba[3] / 255;
                let at = ((py * w + px) * 4) as usize;
                for (n, d) in data[at..at + 4].iter_mut().enumerate() {
                    let ours = if n == 3 { a } else { rgba[n] * a / 255 };
                    *d = (ours + u32::from(*d) * (255 - a) / 255).min(255) as u8;
                }
            }
            pen += font.h_advance(id);
        }
    }
    /// Lines that fit into a width
    pub fn wrap(&self, text: &str, face: Face, size: f32, width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for part in text.split('\n') {
            let mut line = String::new();
            for word in part.split(' ') {
                let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && self.width(&longer, face, size) > width {
                    lines.push(std::mem::replace(&mut line, word.into()));
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        lines
    }
    /// The whole text behind a shortened one that was just written
    pub fn whole(&mut self, text: &str) {
        if let Some(w) = self.words.last_mut() {
            w.1 = text.into();
        }
    }
    /// Several lines. Returns the height.
    pub fn block(&mut self, text: &str, x: f32, y: f32, width: f32, size: f32, align: Align, c: u32) -> f32 {
        let step = size * 1.5;
        let lines = self.wrap(text, Face::Regular, size, width);
        let (height, quiet) = (step * lines.len() as f32, self.quiet);
        if !quiet && !text.is_empty() {
            let middle = if align == Align::Center { x } else if align == Align::Left { x + width / 2.0 } else { x - width / 2.0 };
            self.words.push(((middle, y + height / 2.0), text.replace('\n', " ")));
        }
        self.quiet = true;
        for (i, line) in lines.iter().enumerate() {
            self.text(line, x, y + step * (i as f32 + 0.5), Face::Regular, size, align, c);
        }
        self.quiet = quiet;
        height
    }
    /// One line, shortened at the end if needed
    pub fn short(&self, text: &str, face: Face, size: f32, width: f32) -> String {
        if self.width(text, face, size) <= width {
            return text.into();
        }
        let mut s: String = text.into();
        while s.pop().is_some() && self.width(&format!("{s}…"), face, size) > width {}
        s + "…"
    }
    /// The end of a path matters most.
    pub fn short_path(&self, path: &str, size: f32, width: f32) -> String {
        let fits = |s: &str| self.width(s, Face::Regular, size) <= width;
        let mut starts = path.char_indices().map(|(i, _)| i);
        match starts.find(|i| fits(&if *i == 0 { path.into() } else { format!("…{}", &path[*i..]) })) {
            None | Some(0) => path.into(),
            Some(i) => format!("…{}", &path[i..]),
        }
    }
}
