//! From the contents of a page to drawing commands.
use crate::colour::{parts, ramp, to_rgb};
use crate::object::{File, Lexer, Value, DEEP};
use crate::{rect, Page, Rect};
use alloc::{vec, vec::Vec};

const STEPS: usize = 4_000_000;
/// Pixels of all pictures of a page together.
const PIXELS: usize = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move([f64; 2]),
    Line([f64; 2]),
    /// Two control points and the end.
    Curve([[f64; 2]; 3]),
    Close,
}
pub type Path = Vec<Segment>;

/// Fills the square from (0, 0) to (1, 1), first row at the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Red, green, blue and alpha, not multiplied.
    pub pixels: Vec<u8>,
    /// Only alpha counts, the current fill colour shows through.
    pub stencil: bool,
}

/// Colours are red, green and blue of sRGB from 0 to 1. At the beginning both
/// are black and lines are one point wide.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Save,
    Restore,
    /// a, b, c, d, e, f as in PDF, before the current transformation.
    Transform([f64; 6]),
    LineWidth(f64),
    /// 0 butt, 1 round, 2 square.
    LineCap(u8),
    /// 0 miter, 1 round, 2 bevel.
    LineJoin(u8),
    MiterLimit(f64),
    /// Phase and lengths; without lengths the line is solid.
    Dash(f64, Vec<f64>),
    FillColour([f64; 3]),
    StrokeColour([f64; 3]),
    FillAlpha(f64),
    StrokeAlpha(f64),
    /// 0 Normal, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn,
    /// SoftLight, HardLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity.
    Blend(u8),
    Fill { path: Path, even_odd: bool },
    Stroke(Path),
    FillStroke { path: Path, even_odd: bool },
    Clip { path: Path, even_odd: bool },
    /// Colours at equal distances from one point to the other.
    Linear { points: [[f64; 2]; 2], extend: [bool; 2], colours: Vec<[f64; 3]> },
    /// The same between two circles of x, y and radius.
    Radial { circles: [[f64; 3]; 2], extend: [bool; 2], colours: Vec<[f64; 3]> },
    Picture(Picture),
    /// What follows until `EndGroup` is drawn on its own and then as one.
    BeginGroup,
    EndGroup,
}

pub(crate) const BLEND: [&str; 16] = ["Normal", "Multiply", "Screen", "Overlay", "Darken", "Lighten", "ColorDodge", "ColorBurn", "SoftLight",
    "HardLight", "Difference", "Exclusion", "Hue", "Saturation", "Color", "Luminosity"];
const SAME: [f64; 6] = [1., 0., 0., 1., 0., 0.];

/// First `a`, then `b`.
fn join(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]]
}
fn inverse(m: [f64; 6]) -> Option<[f64; 6]> {
    let d = m[0] * m[3] - m[1] * m[2];
    let r = [m[3] / d, -m[1] / d, -m[2] / d, m[0] / d, (m[2] * m[5] - m[3] * m[4]) / d, (m[1] * m[4] - m[0] * m[5]) / d];
    r.iter().all(|v| v.is_finite()).then_some(r)
}
fn matrix(file: &File, value: &Value) -> [f64; 6] {
    file.numbers(value, 6).try_into().unwrap_or(SAME)
}
fn around(r: Rect) -> Path {
    vec![Segment::Move([r[0], r[1]]), Segment::Line([r[2], r[1]]), Segment::Line([r[2], r[3]]), Segment::Line([r[0], r[3]]), Segment::Close]
}

struct Artist<'a> {
    file: &'a File,
    out: Vec<Command>,
    steps: usize,
    pixels: usize,
}
#[derive(Clone, Copy)]
struct Look<'a> {
    fill: &'a Value,
    stroke: &'a Value,
    /// Fills instead of a colour.
    pattern: Option<&'a Value>,
    ctm: [f64; 6],
}

pub fn page(file: &File, page: &Page) -> Vec<Command> {
    file.start_drawing();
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
    let mut artist = Artist { file, out: Vec::new(), steps: STEPS, pixels: PIXELS };
    artist.out.push(Command::Save);
    artist.out.push(Command::Clip { path: around(page.crop), even_odd: false });
    artist.perform(&code, &page.resources, 0);
    artist.out.push(Command::Restore);
    artist.out
}

impl<'a> Artist<'a> {
    fn perform(&mut self, code: &[u8], resources: &'a Value, deep: usize) {
        use Segment::*;
        let file = self.file;
        let mut l = Lexer::new(code, 0);
        let mut look = Look { fill: &Value::Null, stroke: &Value::Null, pattern: None, ctm: SAME };
        let (mut saved, mut over) = (Vec::new(), 0usize);
        let mut path: Path = Vec::new();
        let (mut at, mut first) = ([0.; 2], [0.; 2]);
        let mut clip = None;
        let mut given: Vec<Value> = Vec::new();
        while self.steps > 0 {
            self.steps -= 1;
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
                    saved.push(look);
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
                (b"gs", _) => self.state(resource("ExtGState", &name(given.first()))),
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
                    self.out.push(Command::FillColour(to_rgb(file, &Value::Null, v, 0)));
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
                        (look.fill, look.pattern) = (space, None);
                        self.out.push(Command::FillColour(zero));
                    } else {
                        look.stroke = space;
                        self.out.push(Command::StrokeColour(zero));
                    }
                }
                (b"sc" | b"scn", v) => match given.last() {
                    Some(Value::Name(n)) => look.pattern = Some(resource("Pattern", n)),
                    Some(_) => {
                        look.pattern = None;
                        self.out.push(Command::FillColour(to_rgb(file, look.fill, v, 0)));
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
                        self.form(object, resources, deep);
                    } else if let Some(picture) = self.picture(object) {
                        self.out.push(Command::Picture(picture));
                    }
                }
                (b"BI", _) => {
                    // A picture among the commands. Its end has to be searched.
                    let end = l.rest().windows(4).position(|w| w[0].is_ascii_whitespace() && &w[1..3] == b"EI" && w[3].is_ascii_whitespace());
                    l.at += end.map_or(l.rest().len(), |n| n + 3);
                }
                _ => {}
            }
        }
        for _ in saved {
            self.out.push(Command::Restore);
        }
    }

    fn paint(&mut self, look: &Look<'a>, path: &Path, fill: bool, stroke: bool, even_odd: bool) {
        let path = path.clone();
        if let (true, Some(pattern)) = (fill, look.pattern) {
            let shading = self.file.entry(pattern, "Shading");
            // The matrix of a pattern counts from the beginning of the page or form.
            if let (Some(back), true) = (inverse(look.ctm), *shading != Value::Null) {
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

    fn shade(&mut self, shading: &Value) {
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
        if !colours.is_empty() {
            self.out.extend(command(colours));
        }
    }

    fn form(&mut self, form: &'a Value, resources: &'a Value, deep: usize) {
        let file = self.file;
        if deep > 12 {
            return;
        }
        let Some((code, None)) = file.unpack(form) else { return };
        let own = file.entry(form, "Resources");
        let group = *file.entry(form, "Group") != Value::Null;
        self.out.push(Command::Save);
        self.out.push(Command::Transform(matrix(file, file.entry(form, "Matrix"))));
        if let Some(bounds) = rect(file, file.entry(form, "BBox")) {
            self.out.push(Command::Clip { path: around(bounds), even_odd: false });
        }
        if group {
            self.out.push(Command::BeginGroup);
        }
        self.perform(&code, if *own == Value::Null { resources } else { own }, deep + 1);
        if group {
            self.out.push(Command::EndGroup);
        }
        self.out.push(Command::Restore);
    }

    fn picture(&mut self, object: &Value) -> Option<Picture> {
        let file = self.file;
        let part = |of, key, high, other| file.limited(of, key, 0., high, other) as usize;
        let (width, height) = (part(object, "Width", 32768., 0.), part(object, "Height", 32768., 0.));
        self.pixels = self.pixels.checked_sub(width * height)?;
        if width * height == 0 {
            return None;
        }
        let stencil = file.entry(object, "ImageMask").is("true");
        let bits = if stencil { 1 } else { part(object, "BitsPerComponent", 16., 8.) };
        let (data, rest) = file.unpack(object)?;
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
            if !(1..=4).contains(&each) || !matches!(bits, 1 | 2 | 4 | 8) || data.len() / row < height {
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
            let most = (1u32 << bits) - 1;
            let mut last = (u32::MAX, [0u8; 3]);
            for (y, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
                let from = &data[y * row..(y + 1) * row];
                for (x, to) in line.chunks_exact_mut(4).enumerate() {
                    let one = |k: usize| {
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
                }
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
        Some(Picture { width, height, pixels, stencil })
    }
}
