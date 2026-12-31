//! Text, marks, drawings and pictures that lie above a page. They are kept as
//! annotations, so other programs show them and can change them too.
use crate::looks::{arrow_head, shape_look, Look};
use crate::value::{dictionary, link, name, number, numbers, put, read_text, text};
use crate::Editor;
use alloc::{format, string::String, vec, vec::Vec};
use libpdf::object::Value;
use libpdf::{rect, Picture, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Highlight,
    Underline,
    Strike,
    Ink,
    Square,
    Circle,
    Line,
    Arrow,
    Picture,
    Note,
    /// A field of a form.
    Field,
    Link,
    /// Known only by its look.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub colour: [f64; 3],
    /// Inside of shapes and behind text.
    pub fill: Option<[f64; 3]>,
    /// Of lines, in points.
    pub width: f64,
    /// Of text, in points.
    pub size: f64,
    pub opacity: f64,
}
impl Default for Style {
    fn default() -> Self {
        Style { colour: [0.; 3], fill: None, width: 2., size: 14., opacity: 1. }
    }
}

/// Something new, in the coordinates of the page.
pub enum Shape<'a> {
    /// The box is measured as the page is shown.
    Text { area: Rect, text: &'a str },
    /// Highlight, underline or strike: bottom left, bottom right, top right and top left of each line.
    Mark { kind: Kind, lines: Vec<[[f64; 2]; 4]>, text: &'a str },
    Ink(Vec<Vec<[f64; 2]>>),
    /// Square or circle.
    Box { kind: Kind, area: Rect },
    Line { from: [f64; 2], to: [f64; 2], arrow: bool },
    Picture { area: Rect, picture: &'a Picture },
    Note { at: [f64; 2], text: &'a str },
}

/// What there is on a page.
#[derive(Clone, Debug)]
pub struct Note {
    pub object: usize,
    pub kind: Kind,
    pub area: Rect,
    pub text: String,
    pub style: Style,
    /// The file asks to leave it as it is.
    pub locked: bool,
}

/// Size of the sign for a note.
const SIGN: f64 = 20.;

fn around(points: impl Iterator<Item = [f64; 2]>, room: f64) -> Rect {
    let r = points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])]);
    if r[0] > r[2] { [0.; 4] } else { [r[0] - room, r[1] - room, r[2] + room, r[3] + room] }
}
/// The corners in the order that other programs expect.
fn corners(q: &[[f64; 2]; 4]) -> [f64; 8] {
    [q[3][0], q[3][1], q[2][0], q[2][1], q[0][0], q[0][1], q[1][0], q[1][1]]
}

impl Editor {
    pub fn notes(&self, page: usize) -> Vec<Note> {
        self.document.annotations(page).into_iter().filter_map(|n| self.note(n)).collect()
    }
    /// Nothing for those that nobody sees.
    pub fn note(&self, object: usize) -> Option<Note> {
        let file = self.document.file();
        let v = self.object(object);
        let flags = file.entry(v, "F").number().unwrap_or(0.) as u32;
        let kind = match file.entry(v, "Subtype") {
            Value::Name(n) => match n.as_slice() {
                b"FreeText" => Kind::Text,
                b"Highlight" => Kind::Highlight,
                b"Underline" => Kind::Underline,
                b"StrikeOut" => Kind::Strike,
                b"Ink" => Kind::Ink,
                b"Square" => Kind::Square,
                b"Circle" => Kind::Circle,
                b"Line" if file.entry(v, "LE").array().iter().any(|e| !e.is("None")) => Kind::Arrow,
                b"Line" => Kind::Line,
                b"Stamp" => Kind::Picture,
                b"Text" => Kind::Note,
                b"Widget" => Kind::Field,
                b"Link" => Kind::Link,
                b"Popup" => return None,
                _ => Kind::Other,
            },
            _ => return None,
        };
        if flags & (2 | 32) != 0 {
            return None;
        }
        let colour = |key| match file.numbers(file.entry(v, key), 4)[..] {
            [g] => Some([g; 3]),
            [r, g, b] => Some([r, g, b]),
            _ => None,
        };
        let mut style = Style { colour: colour("C").unwrap_or([0.; 3]), fill: colour("IC"), ..Style::default() };
        style.opacity = file.entry(v, "CA").number().unwrap_or(1.);
        let border = file.entry(file.entry(v, "BS"), "W").number();
        style.width = border.or_else(|| file.entry(v, "Border").array().get(2).and_then(|w| w.number())).unwrap_or(1.);
        if kind == Kind::Text {
            // `C` is what lies behind the text.
            let own = text_style(&read_text(file.entry(v, "DA")));
            style.fill = colour("C");
            style.colour = own.colour;
            style.size = if own.size > 0. { own.size } else { 12. };
        }
        Some(Note {
            object,
            kind,
            area: rect(file, file.entry(v, "Rect"))?,
            text: read_text(file.entry(v, "Contents")),
            style,
            locked: flags & (64 | 128) != 0,
        })
    }

    fn attach(&mut self, page: usize, mut value: Value) -> Option<usize> {
        let owner = self.document.pages().get(page)?.object;
        put(&mut value, "Type", name("Annot"));
        put(&mut value, "P", link(owner));
        // Printed together with the page.
        put(&mut value, "F", number(4.));
        let note = self.add(value);
        let mut owner_value = self.object(owner).clone();
        let mut all = self.document.file().entry(&owner_value, "Annots").array().to_vec();
        all.push(link(note));
        put(&mut owner_value, "Annots", Value::Array(all));
        self.set(owner, Some(owner_value));
        Some(note)
    }

    /// Adds something to a page. Gives its object.
    pub fn add_note(&mut self, page: usize, shape: Shape, style: &Style) -> Option<usize> {
        if !self.can_change() {
            return None;
        }
        let turned = self.document.pages().get(page)?.rotation;
        let colour = numbers(&style.colour);
        let shown = |a: Rect| if turned % 180 == 90 { (a[3] - a[1], a[2] - a[0]) } else { (a[2] - a[0], a[3] - a[1]) };
        let mut multiply = false;
        let (mut value, look) = match shape {
            Shape::Text { area, text: words } => {
                let (w, h) = shown(area);
                let look = self.text_look(words, w, h, style, turned);
                let mut value = dictionary([("Subtype", name("FreeText")), ("Rect", numbers(&area)), ("Contents", text(words)), ("DA", appearance(style))]);
                if let Some(fill) = style.fill {
                    put(&mut value, "C", numbers(&fill));
                }
                (value, look)
            }
            Shape::Mark { kind, lines, text: words } => {
                if lines.is_empty() {
                    return None;
                }
                let sub = match kind {
                    Kind::Underline => "Underline",
                    Kind::Strike => "StrikeOut",
                    _ => "Highlight",
                };
                multiply = sub == "Highlight";
                let area = around(lines.iter().flatten().copied(), 1.);
                let points: Vec<_> = lines.iter().map(|q| q.to_vec()).collect();
                let all: Vec<f64> = lines.iter().flat_map(corners).collect();
                (dictionary([("Subtype", name(sub)), ("Rect", numbers(&area)), ("QuadPoints", numbers(&all)), ("C", colour), ("Contents", text(words))]), shape_look(kind, area, &points, style))
            }
            Shape::Ink(lines) => {
                let lines: Vec<_> = lines.into_iter().filter(|l| !l.is_empty()).collect();
                if lines.is_empty() {
                    return None;
                }
                let area = around(lines.iter().flatten().copied(), style.width / 2. + 1.);
                let list = lines.iter().map(|l| numbers(&l.concat())).collect();
                (dictionary([("Subtype", name("Ink")), ("Rect", numbers(&area)), ("InkList", Value::Array(list)), ("C", colour), ("BS", border(style))]), shape_look(Kind::Ink, area, &lines, style))
            }
            Shape::Box { kind, area } => {
                let sub = if kind == Kind::Circle { "Circle" } else { "Square" };
                let mut value = dictionary([("Subtype", name(sub)), ("Rect", numbers(&area)), ("C", colour), ("BS", border(style))]);
                if let Some(fill) = style.fill {
                    put(&mut value, "IC", numbers(&fill));
                }
                (value, shape_look(kind, area, &[], style))
            }
            Shape::Line { from, to, arrow } => {
                let kind = if arrow { Kind::Arrow } else { Kind::Line };
                let area = line_area(from, to, arrow, style.width);
                let ends = Value::Array(vec![name("None"), name(if arrow { "OpenArrow" } else { "None" })]);
                (dictionary([("Subtype", name("Line")), ("Rect", numbers(&area)), ("L", numbers(&[from, to].concat())), ("LE", ends), ("C", colour), ("BS", border(style))]), shape_look(kind, area, &[vec![from, to]], style))
            }
            Shape::Picture { area, picture } => {
                let (w, h) = shown(area);
                let look = self.picture_look(picture, w, h, turned)?;
                (dictionary([("Subtype", name("Stamp")), ("Rect", numbers(&area)), ("Name", name("Image"))]), look)
            }
            Shape::Note { at, text: words } => {
                let area = [at[0], at[1] - SIGN, at[0] + SIGN, at[1]];
                (dictionary([("Subtype", name("Text")), ("Rect", numbers(&area)), ("Contents", text(words)), ("Name", name("Note")), ("C", colour)]), shape_look(Kind::Note, area, &[], style))
            }
        };
        if style.opacity < 1. {
            put(&mut value, "CA", number(style.opacity));
        }
        let form = self.write_look(look, style.opacity, multiply);
        put(&mut value, "AP", dictionary([("N", link(form))]));
        let made = self.attach(page, value);
        self.finish();
        made
    }

    pub fn remove_note(&mut self, page: usize, object: usize) {
        let Some(owner) = self.document.pages().get(page).map(|p| p.object) else { return };
        let mut value = self.object(owner).clone();
        // The window with the text of a note goes with it.
        let popup = self.document.file().raw(self.object(object), "Popup").clone();
        let mut all = self.document.file().entry(&value, "Annots").array().to_vec();
        all.retain(|v| *v != link(object) && (popup == Value::Null || *v != popup));
        put(&mut value, "Annots", if all.is_empty() { Value::Null } else { Value::Array(all) });
        self.set(owner, Some(value));
        self.set(object, None);
        self.finish();
    }

    /// Moves a note or gives it another size.
    pub fn place_note(&mut self, object: usize, to: Rect) {
        let Some(note) = self.note(object) else { return };
        let from = note.area;
        let mut value = self.object(object).clone();
        let scale = |i: usize| if from[i + 2] - from[i] > 1e-6 { (to[i + 2] - to[i]) / (from[i + 2] - from[i]) } else { 1. };
        let scale = [scale(0), scale(1)];
        let place = |v: f64, i: usize| to[i % 2] + (v - from[i % 2]) * scale[i % 2];
        put(&mut value, "Rect", numbers(&to));
        for key in ["QuadPoints", "L", "Vertices", "CL"] {
            let old = self.document.file().numbers(self.document.file().entry(&value, key), 1 << 16);
            if !old.is_empty() {
                put(&mut value, key, numbers(&old.iter().enumerate().map(|(i, v)| place(*v, i)).collect::<Vec<_>>()));
            }
        }
        let lines = self.ink(&value);
        if !lines.is_empty() {
            let lines = lines.iter().map(|l| numbers(&l.iter().flatten().enumerate().map(|(i, v)| place(*v, i)).collect::<Vec<_>>())).collect();
            put(&mut value, "InkList", Value::Array(lines));
        }
        let resized = (scale[0] - 1.).abs() > 1e-6 || (scale[1] - 1.).abs() > 1e-6;
        self.set(object, Some(value));
        // A larger box shows more text and not larger text. Lines keep their width.
        if resized && self.has_own_look(note.kind) {
            self.renew(object, note.style, None);
        }
        self.finish();
    }
    fn has_own_look(&self, kind: Kind) -> bool {
        matches!(kind, Kind::Text | Kind::Square | Kind::Circle | Kind::Line | Kind::Arrow | Kind::Ink)
    }
    fn ink(&self, value: &Value) -> Vec<Vec<[f64; 2]>> {
        let file = self.document.file();
        file.entry(value, "InkList").array().iter().map(|l| file.numbers(l, 1 << 16).chunks_exact(2).map(|p| [p[0], p[1]]).collect()).collect()
    }

    /// Other words in a text or a note.
    pub fn change_text(&mut self, object: usize, words: &str) {
        let Some(note) = self.note(object) else { return };
        let mut value = self.object(object).clone();
        put(&mut value, "Contents", text(words));
        // Old words in another form would win in some programs.
        put(&mut value, "RC", Value::Null);
        if note.kind == Kind::Text {
            let turned = self.turned(object);
            let mut area = note.area;
            let lying = turned % 180 == 90;
            let width = if lying { area[3] - area[1] } else { area[2] - area[0] };
            let more = self.text_height(words, width, note.style.size) - if lying { area[2] - area[0] } else { area[3] - area[1] };
            // The box grows downwards, as the page is shown.
            if more > 0. {
                match turned {
                    90 => area[2] += more,
                    180 => area[3] += more,
                    270 => area[0] -= more,
                    _ => area[1] -= more,
                }
                put(&mut value, "Rect", numbers(&area));
            }
        }
        self.set(object, Some(value));
        if note.kind == Kind::Text {
            self.renew(object, note.style, Some(words));
        }
        self.finish();
    }
    pub fn change_style(&mut self, object: usize, style: Style) {
        let Some(note) = self.note(object) else { return };
        let mut value = self.object(object).clone();
        let ink = numbers(&style.colour);
        if note.kind == Kind::Text {
            put(&mut value, "DA", appearance(&style));
            put(&mut value, "C", style.fill.map_or(Value::Null, |f| numbers(&f)));
        } else {
            put(&mut value, "C", ink);
            put(&mut value, "IC", style.fill.map_or(Value::Null, |f| numbers(&f)));
            put(&mut value, "BS", border(&style));
        }
        put(&mut value, "CA", if style.opacity < 1. { number(style.opacity) } else { Value::Null });
        self.set(object, Some(value));
        self.renew(object, style, None);
        self.finish();
    }

    /// How far the drawing of a note is turned to the left.
    fn turned(&self, object: usize) -> u32 {
        let file = self.document.file();
        let look = file.entry(file.entry(self.object(object), "AP"), "N");
        match file.numbers(file.entry(look, "Matrix"), 6)[..] {
            [a, b, ..] if b > 0.5 && a.abs() < 0.5 => 90,
            [a, ..] if a < -0.5 => 180,
            [a, b, ..] if b < -0.5 && a.abs() < 0.5 => 270,
            _ => 0,
        }
    }
    /// Draws a note again after a change.
    fn renew(&mut self, object: usize, style: Style, words: Option<&str>) {
        let Some(note) = self.note(object) else { return };
        let turned = self.turned(object);
        let mut value = self.object(object).clone();
        let file = self.document.file();
        let a = note.area;
        let look: Look = match note.kind {
            Kind::Text => {
                let (w, h) = if turned % 180 == 90 { (a[3] - a[1], a[2] - a[0]) } else { (a[2] - a[0], a[3] - a[1]) };
                let words = words.map_or(note.text, String::from);
                self.text_look(&words, w, h, &style, turned)
            }
            Kind::Highlight | Kind::Underline | Kind::Strike => {
                let all = file.numbers(file.entry(&value, "QuadPoints"), 1 << 16);
                let lines: Vec<_> = all.chunks_exact(8).map(|q| vec![[q[4], q[5]], [q[6], q[7]], [q[2], q[3]], [q[0], q[1]]]).collect();
                shape_look(note.kind, a, &lines, &style)
            }
            Kind::Ink => {
                let lines = self.ink(&value);
                let area = around(lines.iter().flatten().copied(), style.width / 2. + 1.);
                put(&mut value, "Rect", numbers(&area));
                shape_look(note.kind, area, &lines, &style)
            }
            Kind::Line | Kind::Arrow => {
                let Ok([x, y, z, w]) = <[f64; 4]>::try_from(file.numbers(file.entry(&value, "L"), 4)) else { return };
                let area = line_area([x, y], [z, w], note.kind == Kind::Arrow, style.width);
                put(&mut value, "Rect", numbers(&area));
                shape_look(note.kind, area, &[vec![[x, y], [z, w]]], &style)
            }
            Kind::Square | Kind::Circle | Kind::Note => shape_look(note.kind, a, &[], &style),
            _ => return,
        };
        let form = self.write_look(look, style.opacity, note.kind == Kind::Highlight);
        put(&mut value, "AP", dictionary([("N", link(form))]));
        self.set(object, Some(value));
    }
}

fn line_area(a: [f64; 2], b: [f64; 2], arrow: bool, width: f64) -> Rect {
    around([a, b].into_iter(), width / 2. + 1. + if arrow { arrow_head(width) / 2. } else { 0. })
}
fn border(style: &Style) -> Value {
    dictionary([("W", number(style.width)), ("S", name("S"))])
}
/// Colour and size out of `0 0 0 rg /F0 14 Tf`. The size is 0 if it follows the box.
pub fn text_style(looks: &str) -> Style {
    let words: Vec<&str> = looks.split_whitespace().collect();
    let before = |word: &str, n: usize| {
        let at = words.iter().position(|w| *w == word)?.checked_sub(n)?;
        words[at..at + n].iter().map(|w| w.parse().ok()).collect::<Option<Vec<f64>>>()
    };
    let mut style = Style { size: 0., ..Style::default() };
    if let Some([r, g, b]) = before("rg", 3).as_deref() {
        style.colour = [*r, *g, *b];
    } else if let Some([g]) = before("g", 1).as_deref() {
        style.colour = [*g; 3];
    }
    if let Some([size]) = before("Tf", 1).as_deref() {
        style.size = size.clamp(0., 1000.);
    }
    style
}
/// What programs that write the text anew should use.
fn appearance(style: &Style) -> Value {
    let [r, g, b] = style.colour.map(crate::value::digits);
    text(&format!("{r} {g} {b} rg /Helv {} Tf", crate::value::digits(style.size)))
}
