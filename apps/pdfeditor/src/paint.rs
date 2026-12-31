//! Draws the pages into the window.
use crate::layout::{self, from_page, view};
use crate::{app, lack, pointer, ui, Doc};
use alloc::{collections::BTreeMap, rc::Rc};
use anyos_std::{vec, Vec};
use libpdf::draw::{at, join};
use libpdf::{Command, Drawing, Rect, Segment};
use libpdfraster::{paint, paint_part, Surface};

/// Pixels of all pictures of pages together.
const PIXELS: usize = 48 << 20;
/// Pages whose commands are kept.
const DRAWINGS: usize = 10;

struct Picture {
    width: usize,
    height: usize,
    turned: u32,
    pixels: Vec<u32>,
}

/// What need not be read or drawn again.
#[derive(Default)]
pub struct Cache {
    /// By the object of the page.
    drawings: BTreeMap<usize, Rc<Drawing>>,
    pictures: BTreeMap<usize, Picture>,
    notes: BTreeMap<usize, Rc<Drawing>>,
    frame: Vec<u32>,
    pub window: (u32, u32),
}

impl Cache {
    /// After a change of notes, or of pages too.
    pub fn forget(&mut self, pages: bool) {
        self.notes.clear();
        if pages {
            self.drawings.clear();
            self.pictures.clear();
        }
    }
    pub fn drawing(&mut self, doc: &Doc, page: usize) -> Rc<Drawing> {
        let document = doc.editor.document();
        let object = document.pages()[page].object;
        if let Some(d) = self.drawings.get(&object) {
            return d.clone();
        }
        if self.drawings.len() >= DRAWINGS {
            // The one that is farthest away.
            let far = |o: &usize| document.pages().iter().position(|p| p.object == *o).map_or(usize::MAX, |i| i.abs_diff(page));
            if let Some(o) = self.drawings.keys().copied().max_by_key(far) {
                self.drawings.remove(&o);
            }
        }
        let drawing = Rc::new(document.show(page));
        self.drawings.insert(object, drawing.clone());
        drawing
    }
    pub fn lacks(&self, doc: &Doc, page: usize) -> Option<&'static str> {
        let page = doc.editor.document().pages().get(page)?;
        lack(&self.drawings.get(&page.object)?.lacks)
    }
    fn note(&mut self, doc: &Doc, object: usize) -> Rc<Drawing> {
        self.notes.entry(object).or_insert_with(|| Rc::new(doc.editor.document().show_annotation(object))).clone()
    }
    /// Makes the picture of a page if there is none of this size.
    fn picture(&mut self, doc: &Doc, page: usize, width: usize, height: usize) -> bool {
        let p = &doc.editor.document().pages()[page];
        let (object, turned) = (p.object, p.rotation);
        if self.pictures.get(&object).is_some_and(|k| (k.width, k.height, k.turned) == (width, height, turned)) {
            return false;
        }
        self.pictures.remove(&object);
        let mut all: usize = self.pictures.values().map(|p| p.pixels.len()).sum();
        while all + width * height > PIXELS {
            let far = |o: &usize| doc.editor.document().pages().iter().position(|p| p.object == *o).map_or(usize::MAX, |i| i.abs_diff(page));
            let Some(o) = self.pictures.keys().copied().max_by_key(far) else { break };
            all -= self.pictures.remove(&o).map_or(0, |p| p.pixels.len());
        }
        let drawing = self.drawing(doc, page);
        let mut pixels = vec![!0; width * height];
        let m = view(doc.editor.document(), page, 0., 0., width as f64, height as f64);
        paint(&drawing.commands, m, &mut Surface { pixels: &mut pixels, width, height });
        self.pictures.insert(object, Picture { width, height, turned, pixels });
        true
    }
}

pub fn scale() -> f64 {
    ui::theme::get_scale_factor().max(100) as f64 / 100.
}
/// Place of a page in pixels of the canvas.
fn in_pixels(page: usize) -> (i32, i32, usize, usize) {
    let a = app();
    let (p, s, (x, y)) = (a.layout.pages[page], scale(), a.main.offset());
    let whole = |v: f64| (v + 0.5) as i64 as i32;
    (((p.x - x as f64) * s) as i32, ((p.y - y as f64) * s) as i32, whole(p.w * s).max(1) as usize, whole(p.h * s).max(1) as usize)
}
/// From a page to pixels of the canvas.
pub fn pixel_view(page: usize) -> [f64; 6] {
    let a = app();
    let (x, y, w, h) = in_pixels(page);
    view(a.doc.as_ref().unwrap().editor.document(), page, x as f64, y as f64, w as f64, h as f64)
}

pub fn blend(below: u32, colour: u32, alpha: u32) -> u32 {
    let mix = |shift: u32| (((colour >> shift & 255) * alpha + (below >> shift & 255) * (255 - alpha)) / 255) << shift;
    0xff00_0000 | mix(16) | mix(8) | mix(0)
}
/// Fills a box, given in pixels.
pub fn fill(frame: &mut [u32], size: (usize, usize), a: [i32; 4], colour: u32, alpha: u32) {
    let limit = |v: i32, most: usize| v.clamp(0, most as i32) as usize;
    let (l, r) = (limit(a[0], size.0), limit(a[2], size.0));
    for y in limit(a[1], size.1)..limit(a[3], size.1) {
        if l < r {
            for p in &mut frame[y * size.0 + l..y * size.0 + r] {
                *p = blend(*p, colour, alpha);
            }
        }
    }
}
pub fn frame_box(frame: &mut [u32], size: (usize, usize), a: [i32; 4], colour: u32, thick: i32) {
    let [l, t, r, b] = a;
    for part in [[l, t, r, t + thick], [l, b - thick, r, b], [l, t + thick, l + thick, b - thick], [r - thick, t + thick, r, b - thick]] {
        fill(frame, size, part, colour, 255);
    }
}

/// Copies the picture of a page to its place.
pub fn copy(frame: &mut [u32], size: (usize, usize), pixels: &[u32], w: usize, h: usize, x: i32, y: i32) {
    let left = x.max(0) as usize;
    let right = (x + w as i32).clamp(0, size.0 as i32) as usize;
    if left >= right {
        return;
    }
    let from = (left as i32 - x) as usize;
    for row in y.max(0)..(y + h as i32).min(size.1 as i32) {
        let source = (row - y) as usize * w + from;
        let to = row as usize * size.0;
        frame[to + left..to + right].copy_from_slice(&pixels[source..source + right - left]);
    }
}

/// Handles of a note at its corners, in pixels.
pub fn handles(b: Rect) -> [[f64; 2]; 4] {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

pub fn draw() {
    let a = app();
    let Some(doc) = &a.doc else { return };
    let size = a.main.pixels();
    if size.0 == 0 || size.1 == 0 || a.layout.pages.is_empty() {
        return;
    }
    let tc = ui::theme::colors();
    let mut frame = core::mem::take(&mut a.paint.frame);
    frame.clear();
    frame.resize(size.0 * size.1, tc.editor_bg | 0xff00_0000);
    let top = a.main.offset().1 as f64;
    let mut new = false;
    for page in a.layout.between(top, top + a.main.seen.1 as f64) {
        let (x, y, w, h) = in_pixels(page);
        new |= a.paint.picture(doc, page, w, h);
        // A soft edge, so that white pages end somewhere on a light ground.
        frame_box(&mut frame, size, [x - 1, y - 1, x + w as i32 + 1, y + h as i32 + 1], blend(tc.editor_bg, tc.text, 60), 1);
        if let Some(p) = a.paint.pictures.get(&doc.editor.document().pages()[page].object) {
            copy(&mut frame, size, &p.pixels, w, h, x, y);
        }
        let m = pixel_view(page);
        let area = [x, y, x + w as i32, y + h as i32];
        for object in doc.editor.document().annotations(page) {
            // The one that is written lies in a field above it.
            if a.field.as_ref().is_some_and(|f| f.note == Some(object) && f.covers) {
                continue;
            }
            // Shows where something can be filled in. It is not a part of the page.
            if doc.editor.field(object).is_some_and(|f| !f.read_only && f.kind != libpdfedit::FieldKind::Other) {
                if let Some(note) = doc.editor.note(object) {
                    let b = from_page(m, note.area).map(libpdfraster::floor);
                    fill(&mut frame, size, [b[0].max(x), b[1].max(y), b[2].min(area[2]), b[3].min(area[3])], tc.accent, 26);
                }
            }
            let drawing = a.paint.note(doc, object);
            let m = match pointer::moving(object) {
                Some((from, to)) => join(between(from, to), m),
                None => m,
            };
            paint_part(&drawing.commands, m, &mut Surface { pixels: &mut frame, width: size.0, height: size.1 }, area);
        }
        let drawing = a.paint.drawing(doc, page);
        let mut areas = |frame: &mut [u32], range: core::ops::Range<usize>, colour, alpha| {
            for q in libpdfedit::words::quads(&drawing.letters, range) {
                let path = q.iter().enumerate().map(|(i, p)| if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) }).chain([Segment::Close]).collect();
                let commands = [Command::FillColour(rgb(colour)), Command::FillAlpha(alpha), Command::Fill { path, even_odd: false }];
                paint_part(&commands, m, &mut Surface { pixels: frame, width: size.0, height: size.1 }, area);
            }
        };
        for (range, now) in a.search.on(page) {
            areas(&mut frame, range, if now { 0xff9500 } else { 0xffd60a }, if now { 0.6 } else { 0.4 });
        }
        if let Some((_, range)) = a.chosen.as_ref().filter(|c| c.0 == page) {
            areas(&mut frame, range.clone(), tc.accent, 0.35);
        }
        if let Some(commands) = pointer::preview(page) {
            paint_part(&commands, m, &mut Surface { pixels: &mut frame, width: size.0, height: size.1 }, area);
        }
        if let Some((_, object)) = a.note.filter(|n| n.0 == page && a.field.is_none()) {
            if let Some(note) = doc.editor.note(object) {
                let b = from_page(m, pointer::moving(object).map_or(note.area, |m| m.1));
                let s = scale();
                let pixel = |v: f64| libpdfraster::floor(v + 0.5);
                let thick = pixel(s).max(1);
                frame_box(&mut frame, size, [pixel(b[0]) - 2 * thick, pixel(b[1]) - 2 * thick, pixel(b[2]) + 2 * thick, pixel(b[3]) + 2 * thick], tc.accent, thick);
                if pointer::can_resize(note.kind) && !note.locked {
                    for c in handles(b) {
                        let r = |v: f64, by: f64| pixel(v + by * s);
                        fill(&mut frame, size, [r(c[0], -5.), r(c[1], -5.), r(c[0], 5.), r(c[1], 5.)], tc.accent, 255);
                        fill(&mut frame, size, [r(c[0], -3.5), r(c[1], -3.5), r(c[0], 3.5), r(c[1], 3.5)], 0xffffff, 255);
                    }
                }
            }
        }
    }
    a.main.canvas.copy_pixels_from(&frame);
    a.paint.frame = frame;
    if new {
        crate::status();
    }
}

/// The matrix that takes one box to another.
pub fn between(from: Rect, to: Rect) -> [f64; 6] {
    let part = |i: usize| if from[i + 2] - from[i] > 1e-6 { (to[i + 2] - to[i]) / (from[i + 2] - from[i]) } else { 1. };
    let (x, y) = (part(0), part(1));
    [x, 0., 0., y, to[0] - from[0] * x, to[1] - from[1] * y]
}
pub fn rgb(colour: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| (colour >> s & 255) as f64 / 255.)
}

/// Prepares the pages around the ones that are seen.
pub fn ahead() {
    let a = app();
    let Some(doc) = &a.doc else { return };
    let top = a.main.offset().1 as f64;
    let seen = a.layout.between(top, top + a.main.seen.1 as f64);
    for page in [seen.end, seen.start.wrapping_sub(1)] {
        if page < a.layout.pages.len() {
            let (_, _, w, h) = in_pixels(page);
            if w * h < PIXELS / 4 && a.paint.picture(doc, page, w, h) {
                return;
            }
        }
    }
}

/// A page with its notes as a small picture.
pub fn small(doc: &Doc, page: usize, width: usize, height: usize) -> Vec<u32> {
    let document = doc.editor.document();
    let mut pixels = vec![!0; width * height];
    let m = layout::view(document, page, 0., 0., width as f64, height as f64);
    let drawing = app().paint.drawing(doc, page);
    let mut surface = Surface { pixels: &mut pixels, width, height };
    paint(&drawing.commands, m, &mut surface);
    for object in document.annotations(page) {
        paint(&document.show_annotation(object).commands, m, &mut surface);
    }
    pixels
}
pub fn point(m: [f64; 6], x: f64, y: f64) -> Option<[f64; 2]> {
    libpdf::draw::inverse(m).map(|back| at(back, [x, y]))
}
