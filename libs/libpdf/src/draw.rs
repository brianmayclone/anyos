//! From the contents of a page to drawing commands.
use crate::colour::{parts, ramp, to_rgb};
use crate::font::{Font, Substitutes};
use crate::object::{File, Lexer, Value, DEEP};
use crate::text::{Drawing, Lack, Text};
use crate::{rect, Command, Page, Path, Picture, Rect, Segment};
use alloc::{collections::BTreeMap, rc::Rc, vec, vec::Vec};
use core::cell::RefCell;
use libpdfwrite::{Mask, BLEND};

const STEPS: usize = 4_000_000;
/// Pixels of all pictures of a page together.
/// Letters and tiles repeat a path without more bytes in the file.
const PARTS: usize = 2_000_000;
const PIXELS: usize = 64 << 20;

pub const SAME: [f64; 6] = [1., 0., 0., 1., 0., 0.];

/// First `a`, then `b`.
pub fn join(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]]
}
pub fn inverse(m: [f64; 6]) -> Option<[f64; 6]> {
    let d = m[0] * m[3] - m[1] * m[2];
    let r = [m[3] / d, -m[1] / d, -m[2] / d, m[0] / d, (m[2] * m[5] - m[3] * m[4]) / d, (m[1] * m[4] - m[0] * m[5]) / d];
    r.iter().all(|v| v.is_finite()).then_some(r)
}
pub fn matrix(file: &File, value: &Value) -> [f64; 6] {
    file.numbers(value, 6).try_into().unwrap_or(SAME)
}
pub fn around(r: Rect) -> Path {
    vec![Segment::Move([r[0], r[1]]), Segment::Line([r[2], r[1]]), Segment::Line([r[2], r[3]]), Segment::Line([r[0], r[3]]), Segment::Close]
}

pub fn at(m: [f64; 6], p: [f64; 2]) -> [f64; 2] {
    [p[0] * m[0] + p[1] * m[2] + m[4], p[0] * m[1] + p[1] * m[3] + m[5]]
}
/// The outline in other coordinates.
pub fn moved(path: &[Segment], m: [f64; 6]) -> Path {
    path.iter().map(|s| match s {
        Segment::Move(p) => Segment::Move(at(m, *p)),
        Segment::Line(p) => Segment::Line(at(m, *p)),
        Segment::Curve(p) => Segment::Curve(p.map(|p| at(m, p))),
        Segment::Close => Segment::Close,
    }).collect()
}

/// Fonts that were read before, by the place of their dictionary in memory.
/// Must be emptied when an object changes.
pub type Fonts = RefCell<BTreeMap<usize, Rc<Font>>>;

pub struct Artist<'a> {
    pub file: &'a File,
    pub fonts: &'a Fonts,
    pub other: &'a Substitutes,
    pub out: Vec<Command>,
    pub steps: usize,
    pub pixels: usize,
    /// Parts of paths that repeated drawings may still add.
    pub parts: usize,
    pub drawing: Drawing,
    /// From the current form to the page.
    pub base: [f64; 6],
    /// Text counts for selecting. Not so in patterns, letters and notes.
    pub reading: bool,
}
#[derive(Clone)]
pub struct Look<'a> {
    pub fill: &'a Value,
    pub stroke: &'a Value,
    /// Fills instead of a colour.
    pub pattern: Option<&'a Value>,
    /// The colour for a pattern without one.
    pub ink: [f64; 3],
    pub ctm: [f64; 6],
    pub text: Text<'a>,
}

/// The commands of a page as one text.
pub fn code(file: &File, page: &Page) -> Vec<u8> {
    let mut code = Vec::new();
    let mut add = |stream: &Value| {
        if let Some((data, None)) = file.unpack(stream) {
            // Several streams count as one with a space between them.
            code.extend(data);
            code.push(b' ');
        }
    };
    match &page.contents {
        Value::Array(all) => all.iter().for_each(add),
        one => add(one),
    }
    code
}

impl<'a> Artist<'a> {
    pub fn new(file: &'a File, fonts: &'a Fonts, other: &'a Substitutes) -> Self {
        file.start_drawing();
        Artist { file, fonts, other, out: Vec::new(), steps: STEPS, pixels: PIXELS, parts: PARTS, drawing: Drawing::default(), base: SAME, reading: false }
    }
}

pub fn page(file: &File, page: &Page, fonts: &Fonts, other: &Substitutes) -> Drawing {
    let mut artist = Artist::new(file, fonts, other);
    let code = code(file, page);
    artist.reading = true;
    artist.out.push(Command::Save);
    artist.out.push(Command::Clip { path: around(page.crop), even_odd: false });
    artist.perform(&code, &page.resources, 0);
    artist.out.push(Command::Restore);
    artist.drawing.commands = artist.out;
    artist.drawing
}

/// What an annotation looks like, on the page. Nothing if the file does not say.
pub fn annotation(file: &File, note: &Value, fonts: &Fonts, other: &Substitutes) -> Drawing {
    let mut artist = Artist::new(file, fonts, other);
    let mut look = file.entry(file.entry(note, "AP"), "N");
    if let (Value::Dictionary(_, None), Value::Name(state)) = (look, file.entry(note, "AS")) {
        look = file.named(look, state);
    }
    let (Some(place), Value::Dictionary(_, Some(_))) = (rect(file, file.entry(note, "Rect")), look) else { return artist.drawing };
    let own = matrix(file, file.entry(look, "Matrix"));
    let bounds = rect(file, file.entry(look, "BBox")).unwrap_or([0., 0., 1., 1.]);
    let corners = [[0, 1], [2, 1], [2, 3], [0, 3]].map(|[x, y]| at(own, [bounds[x], bounds[y]]));
    let side = |i: usize| corners.iter().fold((f64::MAX, f64::MIN), |s, c| (s.0.min(c[i]), s.1.max(c[i])));
    let (x, y) = (side(0), side(1));
    // The box of the form fills the box of the note.
    let scale = |from: (f64, f64), a: f64, b: f64| if from.1 - from.0 > 1e-6 { (b - a) / (from.1 - from.0) } else { 1. };
    let (sx, sy) = (scale(x, place[0], place[2]), scale(y, place[1], place[3]));
    artist.out.push(Command::Save);
    artist.out.push(Command::Transform([sx, 0., 0., sy, place[0] - x.0 * sx, place[1] - y.0 * sy]));
    // Marks are meant to let the text shine through.
    if file.entry(note, "Subtype").is("Highlight") {
        artist.out.push(Command::Blend(1));
    }
    artist.form(look, &Value::Null, SAME, 0);
    artist.out.push(Command::Restore);
    artist.drawing.commands = artist.out;
    artist.drawing
}

impl<'a> Artist<'a> {
    pub fn perform(&mut self, code: &[u8], resources: &'a Value, deep: usize) {
        use Segment::*;
        let file = self.file;
        let mut l = Lexer::new(code, 0);
        let mut look = Look { fill: &Value::Null, stroke: &Value::Null, pattern: None, ink: [0.; 3], ctm: SAME, text: Text::default() };
        // Where the current command and its numbers begin.
        let mut begin = 0;
        let (mut saved, mut over) = (Vec::new(), 0usize);
        let mut path: Path = Vec::new();
        let (mut at, mut first) = ([0.; 2], [0.; 2]);
        let mut clip = None;
        let mut given: Vec<Value> = Vec::new();
        while self.steps > 0 {
            self.steps -= 1;
            if given.is_empty() {
                l.skip();
                begin = l.at;
            }
            let Some(value) = l.value(0) else { break };
            let Value::Word(word) = value else {
                if given.len() < 33 {
                    given.push(value);
                }
                continue;
            };
            if matches!(word.as_slice(), b"true" | b"false") {
                given.push(Value::Word(word));
                continue;
            }
            let given = core::mem::take(&mut given);
            let x: Vec<f64> = given.iter().map(|v| v.number().unwrap_or(0.)).collect();
            let name = |v: Option<&Value>| if let Some(Value::Name(n)) = v { n.clone() } else { Vec::new() };
            let resource = |kind: &str, key: &[u8]| file.named(file.entry(resources, kind), key);
            match (word.as_slice(), x.as_slice()) {
                (b"q", _) if saved.len() < DEEP => {
                    saved.push(look.clone());
                    self.out.push(Command::Save);
                }
                (b"q", _) => over += 1,
                (b"Q", _) if over > 0 => over -= 1,
                (b"Q", _) => {
                    if let Some(old) = saved.pop() {
                        look = old;
                        self.out.push(Command::Restore);
                    }
                }
                (b"cm", &[a, b, c, d, e, f, ..]) => {
                    let m = [a, b, c, d, e, f];
                    if inverse(m).is_some() {
                        look.ctm = join(m, look.ctm);
                        self.out.push(Command::Transform(m));
                    }
                }
                (b"w", &[w, ..]) => self.out.push(Command::LineWidth(w.abs())),
                (b"J", &[v, ..]) => self.out.push(Command::LineCap(v.clamp(0., 2.) as u8)),
                (b"j", &[v, ..]) => self.out.push(Command::LineJoin(v.clamp(0., 2.) as u8)),
                (b"M", &[v, ..]) => self.out.push(Command::MiterLimit(v.max(1.))),
                (b"d", &[_, phase, ..]) => {
                    let lengths: Vec<f64> = file.numbers(&given[0], 16).iter().map(|v| v.max(0.)).collect();
                    self.out.push(Command::Dash(phase, if lengths.iter().sum::<f64>() > 0. { lengths } else { Vec::new() }));
                }
                (b"gs", _) => {
                    let state = resource("ExtGState", &name(given.first()));
                    if let [font, size] = file.entry(state, "Font").array() {
                        self.choose(&mut look.text, file.follow(font), Vec::new(), file.follow(size).number().unwrap_or(0.));
                    }
                    self.state(state);
                    self.mask(file.entry(state, "SMask"), look.ctm, deep);
                }
                (b"m", &[a, b, ..]) => {
                    at = [a, b];
                    first = at;
                    path.push(Move(at));
                }
                (b"l", &[a, b, ..]) if !path.is_empty() => {
                    at = [a, b];
                    path.push(Line(at));
                }
                (b"c", &[a, b, c, d, e, f, ..]) if !path.is_empty() => {
                    at = [e, f];
                    path.push(Curve([[a, b], [c, d], at]));
                }
                (b"v", &[c, d, e, f, ..]) if !path.is_empty() => {
                    path.push(Curve([at, [c, d], [e, f]]));
                    at = [e, f];
                }
                (b"y", &[a, b, e, f, ..]) if !path.is_empty() => {
                    at = [e, f];
                    path.push(Curve([[a, b], at, at]));
                }
                (b"h", _) if !path.is_empty() => {
                    path.push(Close);
                    at = first;
                }
                (b"re", &[a, b, w, h, ..]) => {
                    path.extend([Move([a, b]), Line([a + w, b]), Line([a + w, b + h]), Line([a, b + h]), Close]);
                    at = [a, b];
                    first = at;
                }
                (b"W", _) => clip = Some(false),
                (b"W*", _) => clip = Some(true),
                (b"n" | b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*", _) => {
                    let mut path = core::mem::take(&mut path);
                    let clip = clip.take();
                    if path.is_empty() {
                        continue;
                    }
                    if matches!(word[0], b's' | b'b') {
                        path.push(Close);
                    }
                    let fill = matches!(word[0], b'f' | b'F' | b'b' | b'B');
                    let stroke = matches!(word[0], b's' | b'S' | b'b' | b'B');
                    self.paint(&look, &path, fill, stroke, word.ends_with(b"*"));
                    if let Some(even_odd) = clip {
                        self.out.push(Command::Clip { path, even_odd });
                    }
                }
                (b"g" | b"rg" | b"k", v) if v.len() >= [1, 3, 4][(word == b"rg") as usize + 2 * (word == b"k") as usize] => {
                    (look.fill, look.pattern) = (&Value::Null, None);
                    look.ink = to_rgb(file, &Value::Null, v, 0);
                    self.out.push(Command::FillColour(look.ink));
                }
                (b"G" | b"RG" | b"K", v) if v.len() >= [1, 3, 4][(word == b"RG") as usize + 2 * (word == b"K") as usize] => {
                    look.stroke = &Value::Null;
                    self.out.push(Command::StrokeColour(to_rgb(file, &Value::Null, v, 0)));
                }
                (b"cs" | b"CS", _) => {
                    // A name alone is one of the simple spaces, which the count of numbers tells.
                    let space = resource("ColorSpace", &name(given.first()));
                    let zero = [0., 0., 0., 1.];
                    let count = if *space == Value::Null { given.first().map_or(0, |v| parts(file, v)) } else { parts(file, space) };
                    let zero = to_rgb(file, space, if count == 4 { &zero } else { &zero[..count.min(3)] }, 0);
                    if word[0] == b'c' {
                        (look.fill, look.pattern, look.ink) = (space, None, zero);
                        self.out.push(Command::FillColour(zero));
                    } else {
                        look.stroke = space;
                        self.out.push(Command::StrokeColour(zero));
                    }
                }
                (b"sc" | b"scn", v) => match given.last() {
                    Some(Value::Name(n)) => {
                        look.pattern = Some(resource("Pattern", n));
                        // A pattern without colours takes the one before its name.
                        if v.len() > 1 {
                            let below = look.fill.array().get(1).map_or(&Value::Null, |v| file.follow(v));
                            look.ink = to_rgb(file, below, &v[..v.len() - 1], 0);
                        }
                    }
                    Some(_) => {
                        look.pattern = None;
                        look.ink = to_rgb(file, look.fill, v, 0);
                        self.out.push(Command::FillColour(look.ink));
                    }
                    None => {}
                },
                (b"SC" | b"SCN", v) if matches!(given.last(), Some(Value::Number(_))) => {
                    self.out.push(Command::StrokeColour(to_rgb(file, look.stroke, v, 0)));
                }
                (b"sh", _) => self.shade(resource("Shading", &name(given.first()))),
                (b"Do", _) => {
                    let object = resource("XObject", &name(given.first()));
                    if file.entry(object, "Subtype").is("Form") {
                        self.form(object, resources, look.ctm, deep);
                    } else if *object != Value::Null {
                        self.show_picture(object, None);
                    }
                }
                (b"BI", _) => {
                    // A picture among the commands.
                    let mut pairs = Vec::new();
                    while let Some(Value::Name(key)) = l.value(0) {
                        let Some(value) = l.value(0) else { break };
                        pairs.push((long_name(key), value));
                    }
                    l.at += 1;
                    let mut object = Value::Dictionary(pairs, None);
                    if let Value::Name(space) = file.entry(&object, "ColorSpace").clone() {
                        let found = resource("ColorSpace", &space);
                        if let (Value::Dictionary(pairs, _), true) = (&mut object, *found != Value::Null) {
                            pairs.iter_mut().filter(|p| p.0 == b"ColorSpace").for_each(|p| p.1 = found.clone());
                        }
                    }
                    let len = self.inline_length(&object, l.rest());
                    let data = &l.rest()[..len];
                    self.show_picture(&object, Some(data));
                    l.at += len;
                    let end = l.rest().windows(2).take(64).position(|w| w == b"EI");
                    l.at += end.map_or(0, |n| n + 2);
                }
                _ => self.text_command(&word, &given, &x, &mut look, resources, (begin, l.at), deep),
            }
        }
        for _ in saved {
            self.out.push(Command::Restore);
        }
    }

    pub fn paint(&mut self, look: &Look<'a>, path: &Path, fill: bool, stroke: bool, even_odd: bool) {
        let path = path.clone();
        if let (true, Some(pattern)) = (fill, look.pattern) {
            let shading = self.file.entry(pattern, "Shading");
            // The matrix of a pattern counts from the beginning of the page or form.
            if self.file.entry(pattern, "PatternType").number() == Some(1.) {
                self.tiles(look, pattern, &path, even_odd);
            } else if let (Some(back), true) = (inverse(look.ctm), *shading != Value::Null) {
                self.out.extend([Command::Save, Command::Clip { path: path.clone(), even_odd },
                    Command::Transform(join(matrix(self.file, self.file.entry(pattern, "Matrix")), back))]);
                self.shade(shading);
                self.out.push(Command::Restore);
            }
            if stroke {
                self.out.push(Command::Stroke(path));
            }
            return;
        }
        match (fill, stroke) {
            (true, true) => self.out.push(Command::FillStroke { path, even_odd }),
            (true, false) => self.out.push(Command::Fill { path, even_odd }),
            (false, true) => self.out.push(Command::Stroke(path)),
            _ => {}
        }
    }

    fn state(&mut self, state: &Value) {
        let file = self.file;
        let number = |key, low, high| file.entry(state, key).number().map(|n| n.clamp(low, high));
        self.out.extend(number("ca", 0., 1.).map(Command::FillAlpha));
        self.out.extend(number("CA", 0., 1.).map(Command::StrokeAlpha));
        self.out.extend(number("LW", 0., 1e6).map(Command::LineWidth));
        self.out.extend(number("LC", 0., 2.).map(|n| Command::LineCap(n as u8)));
        self.out.extend(number("LJ", 0., 2.).map(|n| Command::LineJoin(n as u8)));
        let blend = file.entry(state, "BM");
        let blend = blend.array().first().map_or(blend, |v| file.follow(v));
        self.out.extend(BLEND.iter().position(|n| blend.is(n)).map(|n| Command::Blend(n as u8)));
    }

    /// Soft edges and shadows: a form that says how much is seen.
    fn mask(&mut self, mask: &'a Value, ctm: [f64; 6], deep: usize) {
        let file = self.file;
        if mask.is("None") {
            self.out.push(Command::Mask(None));
        }
        if !matches!(mask, Value::Dictionary(..)) {
            return;
        }
        let form = file.entry(mask, "G");
        if deep > 6 || !matches!(form, Value::Dictionary(_, Some(_))) {
            self.drawing.lacks.insert(Lack::Mask);
            return;
        }
        let before = core::mem::take(&mut self.out);
        let reading = core::mem::replace(&mut self.reading, false);
        self.form(form, &Value::Null, ctm, deep + 1);
        let commands = core::mem::replace(&mut self.out, before);
        self.reading = reading;
        let bright = file.entry(mask, "S").is("Luminosity");
        let below = file.numbers(file.entry(mask, "BC"), 4);
        let below = if below.is_empty() { 0. } else { to_rgb(file, file.entry(file.entry(form, "Group"), "CS"), &below, 0).iter().sum::<f64>() / 3. };
        // A curve that turns light into dark is common, others are left out.
        let curve = file.entry(mask, "TR");
        if !matches!(curve, Value::Null) && !curve.is("Identity") {
            self.drawing.lacks.insert(Lack::Mask);
        }
        self.out.push(Command::Mask(Some(Mask { commands, bright, below })));
    }

    pub fn shade(&mut self, shading: &Value) {
        let file = self.file;
        let at = file.numbers(file.entry(shading, "Coords"), 6);
        let extend = file.entry(shading, "Extend").array();
        let extend = [0, 1].map(|i| extend.get(i).is_some_and(|v| file.follow(v).is("true")));
        let kind = file.entry(shading, "ShadingType").number().unwrap_or(0.) as u32;
        let command = |colours| match (kind, &at[..]) {
            (2, &[a, b, c, d]) => Some(Command::Linear { points: [[a, b], [c, d]], extend, colours }),
            (3, &[a, b, r, c, d, s]) => Some(Command::Radial { circles: [[a, b, r.max(0.)], [c, d, s.max(0.)]], extend, colours }),
            _ => None,
        };
        let colours = ramp(file, shading);
        let found = if colours.is_empty() { None } else { command(colours) };
        if found.is_none() && *shading != Value::Null {
            self.drawing.lacks.insert(Lack::Gradient);
        }
        self.out.extend(found);
    }

    pub fn form(&mut self, form: &'a Value, resources: &'a Value, ctm: [f64; 6], deep: usize) {
        let file = self.file;
        if deep > 12 {
            return;
        }
        let Some((code, None)) = file.unpack(form) else { return };
        let own = file.entry(form, "Resources");
        let group = *file.entry(form, "Group") != Value::Null;
        self.out.push(Command::Save);
        let own_matrix = matrix(file, file.entry(form, "Matrix"));
        let base = self.base;
        self.base = join(own_matrix, join(ctm, base));
        self.out.push(Command::Transform(own_matrix));
        if let Some(bounds) = rect(file, file.entry(form, "BBox")) {
            self.out.push(Command::Clip { path: around(bounds), even_odd: false });
        }
        if group {
            self.out.push(Command::BeginGroup);
        }
        self.perform(&code, if *own == Value::Null { resources } else { own }, deep + 1);
        self.base = base;
        if group {
            self.out.push(Command::EndGroup);
        }
        self.out.push(Command::Restore);
    }

    fn show_picture(&mut self, object: &Value, data: Option<&[u8]>) {
        match self.picture(object, data) {
            Some(picture) => self.out.push(Command::Picture(picture)),
            None => {
                self.drawing.lacks.insert(Lack::Picture);
            }
        }
    }

    /// How many bytes a picture among the commands has.
    fn inline_length(&self, object: &Value, rest: &[u8]) -> usize {
        let file = self.file;
        let part = |key, high| file.limited(object, key, 0., high, 0.) as usize;
        if *file.entry(object, "Filter") == Value::Null {
            let stencil = file.entry(object, "ImageMask").is("true");
            let each = if stencil { 1 } else { parts(file, file.entry(object, "ColorSpace")) * part("BitsPerComponent", 16.) };
            return ((part("Width", 32768.) * each).div_ceil(8) * part("Height", 32768.)).min(rest.len());
        }
        let end = rest.windows(4).position(|w| w[0].is_ascii_whitespace() && &w[1..3] == b"EI" && w[3].is_ascii_whitespace());
        end.unwrap_or(rest.len())
    }

    fn picture(&mut self, object: &Value, given: Option<&[u8]>) -> Option<Picture> {
        let file = self.file;
        let part = |of, key, high, other| file.limited(of, key, 0., high, other) as usize;
        let (width, height) = (part(object, "Width", 32768., 0.), part(object, "Height", 32768., 0.));
        self.pixels = self.pixels.checked_sub(width * height)?;
        if width * height == 0 {
            return None;
        }
        let stencil = file.entry(object, "ImageMask").is("true");
        let bits = if stencil { 1 } else { part(object, "BitsPerComponent", 16., 8.) };
        let (data, rest) = match given {
            Some(data) => file.unpack_bytes(object, data)?,
            None => file.unpack(object)?,
        };
        let decode = file.numbers(file.entry(object, "Decode"), 2);
        let turned = matches!(decode[..], [a, b] if a > b);
        let mut pixels = vec![255u8; width * height * 4];
        if let Some(rest) = rest {
            if !(rest.is("DCTDecode") || rest.is("DCT")) {
                return None;
            }
            let found = libimage::jpeg::probe(&data)?;
            if (found.width as usize, found.height as usize) != (width, height) {
                return None;
            }
            let mut colours = vec![0u32; width * height];
            if libimage::jpeg::decode(&data, &mut colours, &mut vec![0; found.scratch_needed as usize]) != 0 {
                return None;
            }
            for (to, from) in pixels.chunks_exact_mut(4).zip(colours) {
                to[..3].copy_from_slice(&from.to_be_bytes()[1..]);
            }
        } else {
            let space = file.entry(object, "ColorSpace");
            let each = if stencil { 1 } else { parts(file, space) };
            let row = (width * each * bits).div_ceil(8);
            if !(1..=4).contains(&each) || !matches!(bits, 1 | 2 | 4 | 8 | 16) || data.len() / row < height {
                return None;
            }
            // Few colours with a table, which is a stream or a text.
            let list = space.array();
            let table = match list.first().map(|k| file.follow(k)) {
                Some(k) if (k.is("Indexed") || k.is("I")) && list.len() > 3 => {
                    let base = file.follow(&list[1]);
                    let bytes = match file.follow(&list[3]) {
                        Value::Text(t) => t.clone(),
                        stream => file.unpack(stream)?.0,
                    };
                    let inks = parts(file, base);
                    if inks == 0 {
                        return None;
                    }
                    Some(bytes.chunks_exact(inks).take(256).map(|c| to_rgb(file, base, &c.iter().map(|v| *v as f64 / 255.).collect::<Vec<_>>(), 0)).collect::<Vec<_>>())
                }
                _ => None,
            };
            let most = (1u32 << bits.min(8)) - 1;
            // Colours within these limits are clear.
            let clear: Vec<u32> = match file.entry(object, "Mask") {
                mask @ Value::Array(_) => file.numbers(mask, 8).iter().map(|v| *v as u32).collect(),
                _ => Vec::new(),
            };
            let mut last = (u32::MAX, [0u8; 3]);
            for (y, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
                let from = &data[y * row..(y + 1) * row];
                for (x, to) in line.chunks_exact_mut(4).enumerate() {
                    let one = |k: usize| {
                        if bits == 16 {
                            return from[(x * each + k) * 2] as u32;
                        }
                        let n = (x * each + k) * bits;
                        from[n / 8] as u32 >> (8 - bits - n % 8) & most
                    };
                    if stencil {
                        to.copy_from_slice(&[0, 0, 0, if (one(0) == 1) == turned { 255 } else { 0 }]);
                        continue;
                    }
                    let key = (0..each).fold(0, |key, k| key << 8 | one(k));
                    if key != last.0 || (x == 0 && y == 0) {
                        let rgb = match &table {
                            Some(t) => t.get(key as usize).copied().unwrap_or([0.; 3]),
                            None => {
                                let v: Vec<f64> = (0..each).map(|k| one(k) as f64 / most as f64).map(|v| if turned { 1. - v } else { v }).collect();
                                to_rgb(file, space, &v, 0)
                            }
                        };
                        last = (key, rgb.map(|v| (v * 255. + 0.5) as u8));
                    }
                    to[..3].copy_from_slice(&last.1);
                    if clear.len() == 2 * each && (0..each).all(|k| (clear[2 * k]..=clear[2 * k + 1]).contains(&one(k))) {
                        to[3] = 0;
                    }
                }
            }
        }
        let cut = file.entry(object, "Mask");
        if let Value::Dictionary(..) = cut {
            // A second picture with one bit for each point says what is seen.
            let mask = if self.pixels > 0 && file.entry(cut, "Mask") == &Value::Null && file.entry(cut, "ImageMask").is("true") { self.picture(cut, None) } else { None };
            if let Some(mask) = mask {
                for (i, to) in pixels.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (i % width * mask.width / width, i / width * mask.height / height);
                    to[3] = mask.pixels[(y * mask.width + x) * 4 + 3];
                }
            } else {
                self.drawing.lacks.insert(Lack::Picture);
            }
        }
        let soft = file.entry(object, "SMask");
        let (w, h) = (part(soft, "Width", 32768., 0.), part(soft, "Height", 32768., 0.));
        if w * h > 0 && part(soft, "BitsPerComponent", 16., 8.) == 8 {
            if let Some((mask, None)) = file.unpack(soft) {
                if mask.len() >= w * h {
                    for (i, to) in pixels.chunks_exact_mut(4).enumerate() {
                        to[3] = mask[i / width * h / height * w + i % width * w / width];
                    }
                }
            }
        }
        Some(Picture { width, height, pixels: pixels.into(), stencil })
    }
}

/// Pictures among the commands shorten the names of their entries.
fn long_name(key: Vec<u8>) -> Vec<u8> {
    let long: &[u8] = match key.as_slice() {
        b"W" => b"Width",
        b"H" => b"Height",
        b"BPC" => b"BitsPerComponent",
        b"CS" => b"ColorSpace",
        b"D" => b"Decode",
        b"DP" => b"DecodeParms",
        b"F" => b"Filter",
        b"IM" => b"ImageMask",
        _ => return key,
    };
    long.to_vec()
}
