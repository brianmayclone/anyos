//! Text of a page: outlines to draw and characters with their places.
use crate::draw::{at, join, moved, Artist, Look, SAME};
use crate::font::{shown_name, Font};
use crate::object::Value;
use crate::{Command, Path};
use alloc::{collections::BTreeSet, rc::Rc, string::String, vec::Vec};

/// Letters of one page.
const LETTERS: usize = 1 << 20;

/// Something of a page that is not shown, or not as its author saw it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lack {
    /// A picture in a form that cannot be read.
    Picture,
    Gradient,
    /// Soft edges or shadows are drawn without their mask.
    Mask,
    /// Letters whose codes are not known.
    Characters,
    /// The font is not in the file; another one takes its place.
    Font(String),
    /// The page is too large, and parts of it are left out.
    Limit,
}

/// One letter, in the coordinates of the page.
#[derive(Clone, Debug)]
pub struct Letter {
    /// Several characters for joined letters, none if they are not known.
    pub text: String,
    /// The beginning of the letter on its line.
    pub at: [f64; 2],
    /// From there to the beginning of the next one.
    pub along: [f64; 2],
    /// From the line to the top and to the bottom of the font.
    pub up: [f64; 2],
    pub down: [f64; 2],
    /// Which of [`Drawing::runs`] it belongs to.
    pub run: usize,
}

/// Letters that one command shows.
#[derive(Clone, Debug)]
pub struct Run {
    /// First and last byte of the command in [`crate::Document::code`]. Nothing
    /// for text in a form.
    pub code: Option<(usize, usize)>,
    /// Name of the font in the resources of the page.
    pub font: Vec<u8>,
    pub size: f64,
    pub colour: [f64; 3],
    /// From one unit of the font to the page.
    pub matrix: [f64; 6],
    pub first: usize,
    pub count: usize,
    /// What is added to the width of each letter.
    pub between: f64,
    /// Only to be found and copied, such as the text of a scanned page.
    pub hidden: bool,
}

#[derive(Default)]
pub struct Drawing {
    pub commands: Vec<Command>,
    pub letters: Vec<Letter>,
    pub runs: Vec<Run>,
    pub lacks: BTreeSet<Lack>,
}

#[derive(Clone)]
pub struct Text<'a> {
    font: Option<Rc<Font>>,
    source: &'a Value,
    name: Vec<u8>,
    size: f64,
    between: f64,
    words: f64,
    scale: f64,
    line: f64,
    rise: f64,
    mode: u8,
    matrix: [f64; 6],
    start: [f64; 6],
    clip: Rc<Path>,
}
static NOTHING: Value = Value::Null;
impl Default for Text<'_> {
    fn default() -> Self {
        Text { font: None, source: &NOTHING, name: Vec::new(), size: 0., between: 0., words: 0., scale: 1., line: 0., rise: 0., mode: 0, matrix: SAME, start: SAME, clip: Rc::default() }
    }
}

impl<'a> Artist<'a> {
    pub fn choose(&mut self, text: &mut Text<'a>, font: &'a Value, name: Vec<u8>, size: f64) {
        let key = font as *const Value as usize;
        let known = self.fonts.borrow().get(&key).cloned();
        let found = known.unwrap_or_else(|| {
            let found = Rc::new(Font::read(self.file, font));
            // One that lives only as long as this page is not kept.
            self.fonts.borrow_mut().insert(key, found.clone());
            found
        });
        if found.unknown_codes {
            self.drawing.lacks.insert(Lack::Characters);
        }
        (text.font, text.source, text.name, text.size) = (Some(found), font, name, size);
    }

    /// The commands for text; `code` is where the command stands.
    pub fn text_command(&mut self, word: &[u8], given: &[Value], x: &[f64], look: &mut Look<'a>, resources: &'a Value, code: (usize, usize), deep: usize) {
        let file = self.file;
        let next_line = |t: &mut Text, dx: f64, dy: f64| {
            t.start = join([1., 0., 0., 1., dx, dy], t.start);
            t.matrix = t.start;
        };
        let t = &mut look.text;
        match (word, x) {
            (b"BT", _) => (t.matrix, t.start) = (SAME, SAME),
            (b"ET", _) => {
                let path = core::mem::take(&mut t.clip);
                if !path.is_empty() {
                    self.out.push(Command::Clip { path: path.to_vec(), even_odd: false });
                }
            }
            (b"Tf", &[_, size, ..]) => {
                if let Some(Value::Name(name)) = given.first() {
                    let font = file.named(file.entry(resources, "Font"), name);
                    self.choose(t, font, name.clone(), size);
                }
            }
            (b"Tc", &[v, ..]) => t.between = v,
            (b"Tw", &[v, ..]) => t.words = v,
            (b"Tz", &[v, ..]) => t.scale = v / 100.,
            (b"TL", &[v, ..]) => t.line = v,
            (b"Ts", &[v, ..]) => t.rise = v,
            (b"Tr", &[v, ..]) => t.mode = v.clamp(0., 7.) as u8,
            (b"Td", &[dx, dy, ..]) => next_line(t, dx, dy),
            (b"TD", &[dx, dy, ..]) => {
                t.line = -dy;
                next_line(t, dx, dy);
            }
            (b"Tm", &[a, b, c, d, e, f, ..]) => (t.matrix, t.start) = ([a, b, c, d, e, f], [a, b, c, d, e, f]),
            (b"T*", _) => next_line(t, 0., -t.line),
            (b"Tj", _) => self.show_text(given, look, resources, code, deep),
            (b"TJ", _) => {
                if let Some(Value::Array(all)) = given.first() {
                    self.show_text(all, look, resources, code, deep);
                }
            }
            (b"'", _) => {
                next_line(t, 0., -t.line);
                self.show_text(given, look, resources, code, deep);
            }
            (b"\"", &[words, between, ..]) => {
                (t.words, t.between) = (words, between);
                next_line(t, 0., -t.line);
                self.show_text(given.get(2..).unwrap_or(&[]), look, resources, code, deep);
            }
            _ => {}
        }
    }

    /// `parts` are texts and distances between them.
    fn show_text(&mut self, parts: &[Value], look: &mut Look<'a>, resources: &'a Value, code: (usize, usize), deep: usize) {
        let Some(font) = look.text.font.clone() else { return };
        let drawn = font.is_drawn();
        let vertical = font.is_vertical();
        let mut path = Path::new();
        let first = self.drawing.letters.len();
        let t = &look.text;
        let (size, scale) = (t.size, t.scale);
        let unit = |m: [f64; 6]| join([size * scale, 0., 0., size, 0., t.rise], m);
        let to_page = join(look.ctm, self.base);
        let run = Run {
            code: (deep == 0 && self.reading).then_some(code),
            font: t.name.clone(),
            size,
            colour: look.ink,
            matrix: join(unit(t.matrix), to_page),
            first,
            count: 0,
            between: t.between,
            hidden: matches!(t.mode, 3 | 7),
        };
        let mut matrix = t.matrix;
        for part in parts {
            let text = match part {
                Value::Number(back) => {
                    let by = -back / 1000. * size;
                    matrix = join(if vertical { [1., 0., 0., 1., 0., by] } else { [1., 0., 0., 1., by * scale, 0.] }, matrix);
                    continue;
                }
                Value::Text(text) => text,
                _ => continue,
            };
            let mut rest = &text[..];
            while !rest.is_empty() && self.steps > 0 {
                self.steps -= 1;
                let (letter, len) = font.next(rest);
                let bytes = len.clamp(1, rest.len());
                rest = &rest[bytes..];
                let glyph = font.glyph(letter, self.other);
                let place = unit(matrix);
                let space = t.between + if bytes == 1 && letter == 32 { t.words } else { 0. };
                let along = if vertical { [0., space - size] } else { [(glyph.width * size + space) * scale, 0.] };
                let place = if vertical { join([1., 0., 0., 1., -glyph.width / 2., -0.88], place) } else { place };
                if let Some(own) = drawn {
                    if look.text.mode != 3 {
                        self.drawn_letter(&font, letter, look.text.source, join(own, place), resources, look, deep);
                    }
                } else if let Some(left) = self.parts.checked_sub(glyph.path.len()) {
                    self.parts = left;
                    path.extend(moved(&glyph.path, place));
                } else {
                    self.drawing.lacks.insert(Lack::Limit);
                }
                if self.reading && self.drawing.letters.len() < LETTERS {
                    let m = join(place, to_page);
                    let flat = |v: [f64; 2]| [v[0] * m[0] + v[1] * m[2], v[0] * m[1] + v[1] * m[3]];
                    // A letter that is not known is told once for the page.
                    if glyph.text.is_empty() && glyph.width > 0. && !font.embedded {
                        self.drawing.lacks.insert(Lack::Characters);
                    }
                    let steps = join([1., 0., 0., 1., along[0], along[1]], join(matrix, to_page));
                    let here = at(join(matrix, to_page), [0., 0.]);
                    self.drawing.letters.push(Letter {
                        text: glyph.text,
                        at: at(m, [0., 0.]),
                        along: [steps[4] - here[0], steps[5] - here[1]],
                        up: flat([0., font.ascent]),
                        down: flat([0., font.descent]),
                        run: self.drawing.runs.len(),
                    });
                }
                matrix = join([1., 0., 0., 1., along[0], along[1]], matrix);
            }
        }
        if self.reading {
            let count = self.drawing.letters.len() - first;
            self.drawing.runs.push(Run { count, ..run });
        }
        look.text.matrix = matrix;
        if path.is_empty() {
            return;
        }
        let mode = look.text.mode;
        if mode != 3 && mode != 7 {
            // Text that only lies there to be found needs no font.
            if !font.embedded {
                self.drawing.lacks.insert(Lack::Font(shown_name(&font)));
            }
            let (fill, stroke) = (matches!(mode & 3, 0 | 2), matches!(mode & 3, 1 | 2));
            self.paint(look, &path, fill, stroke, false);
        }
        if mode > 3 {
            // A saved state keeps its own copy.
            let copied = if Rc::strong_count(&look.text.clip) > 1 { look.text.clip.len() } else { 0 };
            if let Some(left) = self.parts.checked_sub(copied) {
                self.parts = left;
                Rc::make_mut(&mut look.text.clip).extend(path);
            } else {
                self.drawing.lacks.insert(Lack::Limit);
            }
        }
    }

    /// A letter that is a small page of its own.
    fn drawn_letter(&mut self, font: &Font, code: u32, source: &'a Value, m: [f64; 6], resources: &'a Value, look: &Look<'a>, deep: usize) {
        let file = self.file;
        let Some(program) = font.glyph_name(code).map(|n| file.named(file.entry(source, "CharProcs"), n)) else { return };
        let Some((commands, None)) = file.unpack(program) else { return };
        if deep > 6 {
            return;
        }
        let own = file.entry(source, "Resources");
        let reading = core::mem::replace(&mut self.reading, false);
        let base = self.base;
        self.base = join(m, join(look.ctm, base));
        self.out.push(Command::Save);
        self.out.push(Command::Transform(m));
        self.perform(&commands, if *own == Value::Null { resources } else { own }, deep + 1);
        self.out.push(Command::Restore);
        (self.reading, self.base) = (reading, base);
    }
}
