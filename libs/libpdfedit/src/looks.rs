//! What notes look like: small drawings that every reader shows.
use crate::notes::{Kind, Style};
use crate::value::{dictionary, digits, link, name, number, numbers, pairs, Pairs};
use crate::Editor;
use alloc::{format, string::String, vec, vec::Vec};
use libpdf::object::Value;
use libpdf::{Picture, Rect};

/// Distance of the lines and room around text, in sizes of the font and points.
pub const LINE: f64 = 1.25;
pub const ROOM: f64 = 3.;

fn list(all: &[f64]) -> String {
    all.iter().map(|v| digits(*v)).collect::<Vec<_>>().join(" ")
}
/// An ellipse in a box, as four curves.
fn ellipse([l, b, r, t]: Rect) -> String {
    let (x, y, w, h) = ((l + r) / 2., (b + t) / 2., (r - l) / 2., (t - b) / 2.);
    let k = 0.5523;
    let curve = |p: [f64; 6]| format!("{} c\n", list(&p));
    format!("{} m\n", list(&[x + w, y]))
        + &curve([x + w, y + k * h, x + k * w, y + h, x, y + h])
        + &curve([x - k * w, y + h, x - w, y + k * h, x - w, y])
        + &curve([x - w, y - k * h, x - k * w, y - h, x, y - h])
        + &curve([x + k * w, y - h, x + w, y - k * h, x + w, y])
        + "h\n"
}

pub struct Look {
    pub commands: String,
    pub bounds: Rect,
    /// Degrees to the left, for pages that are shown turned.
    pub turned: u32,
    pub resources: Pairs,
}

impl Editor {
    /// Makes or replaces the drawing of a note. Gives its object.
    pub(crate) fn write_look(&mut self, look: Look, opacity: f64, multiply: bool) -> usize {
        let mut resources = look.resources;
        let mut commands = String::new();
        if opacity < 1. || multiply {
            let mut state = pairs([("ca", number(opacity)), ("CA", number(opacity))]);
            if multiply {
                state.push((b"BM".to_vec(), name("Multiply")));
            }
            resources.push((b"ExtGState".to_vec(), dictionary([("G0", Value::Dictionary(state, None))])));
            commands.push_str("/G0 gs\n");
        }
        commands += &look.commands;
        let (s, c) = libpdf::turn(look.turned as f64);
        let form = pairs([
            ("Type", name("XObject")), ("Subtype", name("Form")), ("BBox", numbers(&look.bounds)),
            ("Matrix", numbers(&[c, s, -s, c, 0., 0.])), ("Resources", Value::Dictionary(resources, None)),
        ]);
        self.add_stream(form, commands.as_bytes())
    }

    pub fn text_height(&self, text: &str, width: f64, size: f64) -> f64 {
        self.lines(text, (width - 2. * ROOM) / size).len() as f64 * size * LINE + 2. * ROOM
    }
    /// The width that text takes without breaking lines.
    pub fn text_width(&self, text: &str, size: f64) -> f64 {
        self.lines(text, f64::MAX).iter().fold(0f64, |w, l| w.max(l.width)) * size + 2. * ROOM + 0.5
    }

    pub(crate) fn text_look(&mut self, text: &str, width: f64, height: f64, style: &Style, turned: u32) -> Look {
        let mut commands = String::new();
        if let Some(fill) = style.fill {
            commands += &format!("{} rg 0 0 {} re f\n", list(&fill), list(&[width, height]));
        }
        commands += &format!("BT\n{} rg\n", list(&style.colour));
        let size = style.size;
        let mut y = height - ROOM - size * 0.97;
        for line in self.lines(text, (width - 2. * ROOM) / size) {
            commands += &format!("1 0 0 1 {} Tm\n", list(&[ROOM, y]));
            for piece in &line.pieces {
                let codes: String = piece.codes.iter().map(|b| format!("{b:02X}")).collect();
                commands += &format!("/F{} {} Tf <{codes}> Tj\n", piece.font, digits(size));
            }
            y -= size * LINE;
        }
        commands += "ET\n";
        let fonts = self.write_fonts(text);
        Look { commands, bounds: [0., 0., width, height], turned, resources: vec![(b"Font".to_vec(), fonts)] }
    }

    pub(crate) fn picture_look(&mut self, picture: &Picture, width: f64, height: f64, turned: u32) -> Option<Look> {
        let count = picture.width.checked_mul(picture.height)?;
        if count == 0 || picture.pixels.len() / 4 < count {
            return None;
        }
        let about = |space: &str| pairs([
            ("Type", name("XObject")), ("Subtype", name("Image")), ("Width", number(picture.width as f64)), ("Height", number(picture.height as f64)),
            ("BitsPerComponent", number(8.)), ("ColorSpace", name(space)),
        ]);
        let points = picture.pixels.chunks_exact(4).take(count);
        let colours: Vec<u8> = points.clone().flat_map(|c| [c[0], c[1], c[2]]).collect();
        let mut image = about("DeviceRGB");
        if points.clone().any(|c| c[3] != 255) {
            let alpha: Vec<u8> = points.map(|c| c[3]).collect();
            let mask = self.add_stream(about("DeviceGray"), &alpha);
            image.push((b"SMask".to_vec(), link(mask)));
        }
        let image = self.add_stream(image, &colours);
        Some(Look {
            commands: format!("q {} cm /I0 Do Q\n", list(&[width, 0., 0., height, 0., 0.])),
            bounds: [0., 0., width, height],
            turned,
            resources: vec![(b"XObject".to_vec(), dictionary([("I0", link(image))]))],
        })
    }
}

/// Shapes without text, in the coordinates of the page.
pub fn shape_look(kind: Kind, area: Rect, points: &[Vec<[f64; 2]>], style: &Style) -> Look {
    let colour = list(&style.colour);
    let half = style.width / 2.;
    let inner = [area[0] + half, area[1] + half, area[2] - half, area[3] - half];
    let mut c = String::new();
    let row = |all: &[[f64; 2]]| -> String {
        all.iter().enumerate().map(|(i, p)| format!("{} {}\n", list(p), if i == 0 { "m" } else { "l" })).collect()
    };
    let paint = |fill: Option<[f64; 3]>| if fill.is_some() { "B" } else { "S" };
    let begin = format!("{colour} RG {} w\n", digits(style.width))
        + &style.fill.map_or(String::new(), |f| format!("{} rg\n", list(&f)));
    match kind {
        Kind::Highlight => {
            c += &format!("{colour} rg\n");
            for q in points {
                // Marks run a little over the letters at both ends, in a soft curve.
                c += &row(q);
                c += "h f\n";
            }
        }
        Kind::Underline | Kind::Strike => {
            c += &format!("{colour} RG\n");
            for q in points {
                let [a, b, d, e] = q[..] else { continue };
                // Bottom left, bottom right, top right and top left.
                let part = if kind == Kind::Underline { 0.1 } else { 0.42 };
                let mix = |low: [f64; 2], high: [f64; 2]| [low[0] + (high[0] - low[0]) * part, low[1] + (high[1] - low[1]) * part];
                let height = libpdf::root((e[0] - a[0]) * (e[0] - a[0]) + (e[1] - a[1]) * (e[1] - a[1]));
                c += &format!("{} w\n", digits((height * 0.06).max(0.5)));
                c += &row(&[mix(a, e), mix(b, d)]);
                c += "S\n";
            }
        }
        Kind::Square => c += &format!("{begin}{} re {}\n", list(&[inner[0], inner[1], inner[2] - inner[0], inner[3] - inner[1]]), paint(style.fill)),
        Kind::Circle => c += &format!("{begin}{}{}\n", ellipse(inner), paint(style.fill)),
        Kind::Ink => {
            c += &format!("{begin}1 J 1 j\n");
            for line in points {
                c += &smooth(line);
                c += "S\n";
            }
        }
        Kind::Line | Kind::Arrow => {
            let Some(&[a, b]) = points.first().map(|p| &p[..]) else { return empty(area) };
            c += &format!("{begin}1 J 1 j\n{}S\n", row(&[a, b]));
            if kind == Kind::Arrow {
                let [left, right] = barbs(a, b, style.width);
                c += &format!("{}S\n", row(&[left, b, right]));
            }
        }
        Kind::Note => {
            // A sheet with three lines.
            let [l, b, r, t] = area;
            let (w, h) = (r - l, t - b);
            c += &format!("{colour} rg 0.25 G 0.8 w\n{} re B\n", list(&[l + 0.5, b + 0.5, w - 1., h - 1.]));
            for i in 1..4 {
                let y = b + h * i as f64 / 4.;
                c += &format!("{}S\n", row(&[[l + w * 0.2, y], [r - w * 0.2, y]]));
            }
        }
        _ => {}
    }
    Look { commands: c, bounds: area, turned: 0, resources: Vec::new() }
}
fn empty(area: Rect) -> Look {
    Look { commands: String::new(), bounds: area, turned: 0, resources: Vec::new() }
}
pub fn arrow_head(width: f64) -> f64 {
    width * 4. + 5.
}

/// A line by hand through the middles between its points.
fn smooth(p: &[[f64; 2]]) -> String {
    let Some(first) = p.first() else { return String::new() };
    let mut out = format!("{} m\n", list(first));
    if p.len() < 3 {
        return out + &format!("{} l\n", list(p.last().unwrap()));
    }
    let mut now = *first;
    for i in 1..p.len() - 1 {
        let (c, next) = (p[i], p[i + 1]);
        let end = if i + 2 == p.len() { next } else { [(c[0] + next[0]) / 2., (c[1] + next[1]) / 2.] };
        let near = |a: [f64; 2]| [a[0] + (c[0] - a[0]) * 2. / 3., a[1] + (c[1] - a[1]) * 2. / 3.];
        out += &format!("{} {} {} c\n", list(&near(now)), list(&near(end)), list(&end));
        now = end;
    }
    out
}

/// The outline of a shape while it is drawn, on the way from one corner or end to the other.
pub fn shape(kind: Kind, a: [f64; 2], b: [f64; 2], style: &Style) -> libpdf::Path {
    use libpdf::Segment::{Close, Curve, Line, Move};
    match kind {
        Kind::Line => vec![Move(a), Line(b)],
        Kind::Arrow => {
            let [left, right] = barbs(a, b, style.width);
            vec![Move(a), Line(b), Move(left), Line(b), Line(right)]
        }
        Kind::Circle => {
            let (x, y, w, h) = ((a[0] + b[0]) / 2., (a[1] + b[1]) / 2., (b[0] - a[0]) / 2., (b[1] - a[1]) / 2.);
            let k = 0.5523;
            vec![
                Move([x + w, y]),
                Curve([[x + w, y + k * h], [x + k * w, y + h], [x, y + h]]),
                Curve([[x - k * w, y + h], [x - w, y + k * h], [x - w, y]]),
                Curve([[x - w, y - k * h], [x - k * w, y - h], [x, y - h]]),
                Curve([[x + k * w, y - h], [x + w, y - k * h], [x + w, y]]),
                Close,
            ]
        }
        _ => vec![Move(a), Line([b[0], a[1]]), Line(b), Line([a[0], b[1]]), Close],
    }
}
/// The two ends of an arrow head.
fn barbs(a: [f64; 2], b: [f64; 2], width: f64) -> [[f64; 2]; 2] {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let length = libpdf::root(x * x + y * y).max(0.01);
    let head = arrow_head(width).min(length) / length;
    let (x, y) = (x * head, y * head);
    [0.5, -0.5].map(|s| [b[0] - x - y * s, b[1] - y + x * s])
}
