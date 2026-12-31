//! Changes text that a page already has.
//!
//! A line consists of commands that show some letters each. Only the commands
//! with changed letters are written anew. What follows on the line moves along,
//! and everything else keeps its place, because each command still ends where
//! it ended before.
use crate::value::{digits, link, put, write};
use crate::words::{dot, gap, length, minus, Gap};
use crate::Editor;
use alloc::{format, string::String, vec::Vec};
use core::ops::Range;
use libpdf::font::Font;
use libpdf::object::{Lexer, Value};
use libpdf::{Drawing, Letter, Rect};

/// A line of a page that can be changed.
#[derive(Clone, Debug)]
pub struct Line {
    pub letters: Range<usize>,
    pub text: String,
    pub area: Rect,
    pub size: f64,
    runs: Range<usize>,
}

/// A piece of the new page: where it goes in the old one, and what it says.
struct Patch {
    code: (usize, usize),
    text: Vec<u8>,
}

/// One command that shows text, taken apart.
struct Shown {
    /// What it does before it shows something.
    before: Vec<u8>,
    parts: Vec<Value>,
}
fn take_apart(code: &[u8]) -> Option<Shown> {
    let mut l = Lexer::new(code, 0);
    let mut given = Vec::new();
    let word = loop {
        match l.value(0)? {
            Value::Word(w) => break w,
            v => given.push(v),
        }
    };
    let (before, parts) = match word.as_slice() {
        b"Tj" => (Vec::new(), given),
        b"TJ" => (Vec::new(), given.first()?.array().to_vec()),
        b"'" => (b"T*\n".to_vec(), given),
        b"\"" => {
            let (words, between) = (given.first()?.number()?, given.get(1)?.number()?);
            (format!("{} Tw {} Tc T*\n", digits(words), digits(between)).into_bytes(), given.split_off(2))
        }
        _ => return None,
    };
    Some(Shown { before, parts })
}

fn sum(letters: &[Letter], unit: [f64; 2]) -> f64 {
    letters.iter().map(|l| dot(l.along, unit)).sum::<f64>() / dot(unit, unit).max(1e-12)
}
fn numbers(parts: &[Value]) -> f64 {
    parts.iter().filter_map(|p| p.number()).sum::<f64>() / 1000.
}
/// Moves the place for the next letter by so many widths of the size.
fn jump(by: f64, out: &mut Vec<u8>) {
    if by.abs() > 1e-6 {
        out.extend(format!("[{}] TJ\n", digits(-by * 1000.)).bytes());
    }
}

impl Editor {
    /// The line with a letter. Nothing if its commands cannot be changed one by one.
    pub fn line_at(&self, drawing: &Drawing, letter: usize) -> Option<Line> {
        let letters = &drawing.letters;
        let at = letters.get(letter)?.run;
        let good = |run: usize| {
            let r = &drawing.runs[run];
            r.code.is_some() && !r.hidden && r.count > 0 && letters[r.first..r.first + r.count].iter().all(|l| !l.text.is_empty())
        };
        // Columns and cells of a table are far apart.
        let joined = |a: usize, b: usize| {
            let (a, b) = (&letters[a], &letters[b]);
            let high = length(minus(a.up, a.down));
            let way = length(minus(b.at, [a.at[0] + a.along[0], a.at[1] + a.along[1]]));
            let turned = (a.along[0] * b.along[1] - a.along[1] * b.along[0]).abs() > 0.01 * length(a.along) * length(b.along);
            gap(a, b) != Gap::Line && way < high * 1.5 && !turned
        };
        if !good(at) {
            return None;
        }
        // Commands without letters, such as a jump, lie between.
        let before = |i: usize| drawing.runs[..i].iter().rposition(|r| r.count > 0);
        let after = |i: usize| drawing.runs[i + 1..].iter().position(|r| r.count > 0).map(|n| i + 1 + n);
        let (mut first, mut last) = (at, at);
        while let Some(b) = before(first).filter(|b| good(*b) && joined(drawing.runs[*b].first + drawing.runs[*b].count - 1, drawing.runs[first].first)) {
            first = b;
        }
        while let Some(a) = after(last).filter(|a| good(*a) && joined(drawing.runs[last].first + drawing.runs[last].count - 1, drawing.runs[*a].first)) {
            last = a;
        }
        let range = drawing.runs[first].first..drawing.runs[last].first + drawing.runs[last].count;
        let line = &letters[range.clone()];
        // Several lines in one command cannot be told apart here.
        if line.windows(2).any(|w| gap(&w[0], &w[1]) == Gap::Line) {
            return None;
        }
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for l in line {
            for v in [l.up, l.down] {
                for along in [[0.; 2], l.along] {
                    let p = [l.at[0] + v[0] + along[0], l.at[1] + v[1] + along[1]];
                    area = [area[0].min(p[0]), area[1].min(p[1]), area[2].max(p[0]), area[3].max(p[1])];
                }
            }
        }
        let m = drawing.runs[at].matrix;
        Some(Line { text: crate::words::text(letters, range.clone()), letters: range, area, size: length([m[2], m[3]]), runs: first..last + 1 })
    }

    /// The commands to write anew, and the text for them.
    fn changed_part(&self, drawing: &Drawing, line: &Line, text: &str) -> Option<(Vec<usize>, Vec<usize>, String)> {
        let runs: Vec<usize> = line.runs.clone().filter(|r| drawing.runs[*r].count > 0).collect();
        let words: Vec<String> = runs.iter().map(|r| {
            let first = drawing.runs[*r].first;
            let all = crate::words::text(&drawing.letters, first..first + drawing.runs[*r].count);
            let apart = first > line.letters.start && gap(&drawing.letters[first - 1], &drawing.letters[first]) == Gap::Space;
            if apart { format!(" {all}") } else { all }
        }).collect();
        let (mut rest, mut front) = (text, 0);
        while let Some(shorter) = words.get(front).and_then(|w| rest.strip_prefix(w.as_str())) {
            (rest, front) = (shorter, front + 1);
        }
        let mut back = runs.len();
        while let Some(shorter) = (back > front).then(|| rest.strip_suffix(words[back - 1].as_str())).flatten() {
            (rest, back) = (shorter, back - 1);
        }
        let mut rest = String::from(rest);
        if front == back {
            if rest.is_empty() {
                return None;
            }
            // Between two commands, or at the end.
            if front > 0 {
                front -= 1;
                rest = format!("{}{rest}", words[front]);
            } else {
                rest += &words[back];
                back += 1;
            }
        }
        // The distance to the command before stays, so its space is not written.
        while words[front].starts_with(' ') && gap_before(drawing, line, runs[front]) {
            if let Some(shorter) = rest.strip_prefix(' ') {
                rest = shorter.into();
                break;
            }
            if front == 0 {
                break;
            }
            front -= 1;
            rest = format!("{}{rest}", words[front]);
        }
        Some((runs[front..back].to_vec(), runs[back..].to_vec(), rest))
    }

    fn font_of(&self, page: usize, name: &[u8]) -> Font {
        let file = self.document.file();
        Font::read(file, file.named(file.entry(self.document.resources(page), "Font"), name))
    }

    /// A character of the new text that the font of the line does not have.
    pub fn lacking(&self, page: usize, drawing: &Drawing, line: &Line, text: &str) -> Option<char> {
        let (runs, _, words) = self.changed_part(drawing, line, text)?;
        let font = self.font_of(page, &drawing.runs[*runs.first()?].font);
        words.chars().find(|c| *c != ' ' && font.bytes_for(*c, &self.document.substitutes).is_none())
    }

    /// Writes a line anew. `other` takes the fonts of the system for what is changed.
    pub fn rewrite(&mut self, page: usize, drawing: &Drawing, line: &Line, text: &str, other: bool) -> bool {
        let text: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        let Some((runs, after, words)) = self.changed_part(drawing, line, &text).filter(|_| self.can_change()) else { return false };
        // First without moving anything, to see how long the new text is.
        let Some(long) = self.write_line(page, drawing, line, &runs, &after, &words, other, None) else {
            self.cancel();
            return false;
        };
        if self.write_line(page, drawing, line, &runs, &after, &words, other, Some(long)).is_none() || !self.others_stay(page, drawing, line) {
            self.cancel();
            return false;
        }
        self.finish();
        true
    }
    /// Drops what the current step has changed.
    fn cancel(&mut self) {
        let step = core::mem::take(&mut self.now);
        self.exchange(step);
    }
    /// Everything outside of the line is where it was.
    fn others_stay(&self, page: usize, before: &Drawing, line: &Line) -> bool {
        let now = self.document.show(page);
        let count = now.letters.len() - (before.letters.len() - line.letters.len()).min(now.letters.len());
        let same = |a: &Letter, b: &Letter| a.text == b.text && length(minus(a.at, b.at)) < 0.05;
        let (start, end) = (line.letters.start, line.letters.end);
        now.letters.len() + line.letters.len() >= before.letters.len()
            && before.letters[..start].iter().zip(&now.letters).all(|(a, b)| same(a, b))
            && before.letters[end..].iter().zip(&now.letters[(start + count).min(now.letters.len())..]).all(|(a, b)| same(a, b))
    }

    /// Writes the page with the new line. `long` is how long the new text is, in
    /// widths of the size. The first time it is not known yet and given back.
    #[allow(clippy::too_many_arguments)]
    fn write_line(&mut self, page: usize, drawing: &Drawing, line: &Line, runs: &[usize], after: &[usize], words: &str, other: bool, long: Option<f64>) -> Option<f64> {
        // The page as it was, also the second time.
        let old = if long.is_some() { None } else { Some(self.document.code(page)) };
        let first = &drawing.runs[*runs.first()?];
        let unit = [first.matrix[0], first.matrix[1]];
        let mut patches = Vec::new();
        let code = match old {
            Some(code) => code,
            None => core::mem::take(&mut self.page_code),
        };
        let shown = |run: usize| take_apart(code.get(drawing.runs[run].code?.0..drawing.runs[run].code?.1)?);
        let of = |run: usize| &drawing.letters[drawing.runs[run].first..drawing.runs[run].first + drawing.runs[run].count];

        // The new text in place of the first command.
        let parts = shown(*runs.first()?)?;
        let mut text = parts.before;
        let lead: Vec<Value> = parts.parts.iter().take_while(|p| p.number().is_some()).cloned().collect();
        let start = -numbers(&lead);
        jump(start, &mut text);
        // Some programs only move the place with the distance of a short command.
        let between = runs.iter().map(|r| &drawing.runs[*r]).max_by_key(|r| r.count)?.between;
        let own_distance = |v: f64, out: &mut Vec<u8>| if between != first.between { out.extend(format!("{} Tc\n", digits(v)).bytes()) };
        own_distance(between, &mut text);
        let begin = text.len();
        let mut resources = None;
        if other {
            let fonts = self.lines(words, f64::MAX);
            resources = Some(self.write_fonts(words));
            for piece in fonts.iter().flat_map(|l| &l.pieces) {
                text.extend(format!("/anyOSF{} {} Tf <", piece.font, digits(first.size)).bytes());
                text.extend(piece.codes.iter().flat_map(|b| format!("{b:02X}").into_bytes()));
                text.extend(b"> Tj\n");
            }
            write(self.document.file(), &Value::Name(first.font.clone()), &mut text);
            text.extend(format!(" {} Tf\n", digits(first.size)).bytes());
        } else {
            let font = self.font_of(page, &first.font);
            let width = space_width(&drawing.letters[line.letters.clone()], unit);
            let (mut all, mut codes) = (Vec::new(), Vec::new());
            for c in words.chars() {
                if let Some(bytes) = font.bytes_for(c, &self.document.substitutes) {
                    codes.extend(bytes);
                } else if c == ' ' {
                    // Many files have no space, only a distance.
                    if !codes.is_empty() {
                        all.push(Value::Text(core::mem::take(&mut codes)));
                    }
                    all.push(Value::Number(-width * 1000.));
                } else {
                    return None;
                }
            }
            if !codes.is_empty() {
                all.push(Value::Text(codes));
            }
            write(self.document.file(), &Value::Array(all), &mut text);
            text.extend(b" TJ\n");
        }
        let written = begin..text.len();
        own_distance(first.between, &mut text);
        let whole = sum(of(runs[0]), unit) - numbers(&parts.parts);
        if let Some(long) = long {
            jump(whole - start - long, &mut text);
        }
        patches.push(Patch { code: first.code?, text });

        // Where the old text ended, on the line from its beginning.
        let last = of(*runs.last()?).last()?;
        let from = of(runs[0]).first()?.at;
        let end = [last.at[0] + last.along[0], last.at[1] + last.along[1]];
        let old_long = dot(minus(end, from), unit) / dot(unit, unit).max(1e-12);
        let moved = (long.unwrap_or(old_long) - old_long) * length(unit);
        for &run in &runs[1..] {
            let own = [drawing.runs[run].matrix[0], drawing.runs[run].matrix[1]];
            let parts = shown(run)?;
            let mut text = parts.before;
            jump(sum(of(run), own) - numbers(&parts.parts), &mut text);
            patches.push(Patch { code: drawing.runs[run].code?, text });
        }
        for &run in after {
            let own = [drawing.runs[run].matrix[0], drawing.runs[run].matrix[1]];
            let by = moved / length(own).max(1e-9);
            let parts = shown(run)?;
            let mut text = parts.before;
            jump(by, &mut text);
            write(self.document.file(), &Value::Array(parts.parts), &mut text);
            text.extend(b" TJ\n");
            jump(-by, &mut text);
            patches.push(Patch { code: drawing.runs[run].code?, text });
        }

        let mut new = Vec::with_capacity(code.len() + 256);
        let mut at = 0;
        let mut place = 0..0;
        for (i, patch) in patches.iter().enumerate() {
            new.extend(code.get(at..patch.code.0)?);
            new.push(b'\n');
            if i == 0 {
                place = new.len() + written.start..new.len() + written.end;
            }
            new.extend(&patch.text);
            at = patch.code.1;
        }
        new.extend(code.get(at..)?);
        self.page_code = code;
        self.put_code(page, &new, resources);
        if long.is_some() {
            self.page_code = Vec::new();
            return long;
        }
        let now = self.document.show(page);
        let mut total = 0.;
        for run in now.runs.iter().filter(|r| r.code.is_some_and(|c| place.contains(&c.0))) {
            total += sum(&now.letters[run.first..run.first + run.count], unit);
        }
        // Distances in the new text are not letters.
        if !other {
            if let Some(shown) = take_apart(new.get(place)?) {
                total -= numbers(&shown.parts);
            }
        }
        Some(total)
    }

    fn put_code(&mut self, page: usize, code: &[u8], fonts: Option<Value>) {
        let number = self.document.pages()[page].object;
        let mut value = self.object(number).clone();
        // Only a stream that was made here for this page is written over. Another
        // page may share any other one.
        let own = match self.document.file().raw(&value, "Contents") {
            Value::Reference(n) if self.page_streams.get(&number) == Some(n) => Some(*n),
            _ => None,
        };
        let stream = self.stream(Vec::new(), code);
        let contents = match own {
            Some(n) => {
                self.set(n, Some(stream));
                n
            }
            None => {
                let n = self.add(stream);
                self.page_streams.insert(number, n);
                n
            }
        };
        put(&mut value, "Contents", link(contents));
        if let Some(Value::Dictionary(new, _)) = fonts {
            let mut resources = self.document.resources(page).clone();
            let mut all = self.document.file().entry(&resources, "Font").clone();
            if !matches!(all, Value::Dictionary(..)) {
                all = Value::Dictionary(Vec::new(), None);
            }
            for (name, font) in new {
                put(&mut all, &format!("anyOS{}", String::from_utf8_lossy(&name)), font);
            }
            put(&mut resources, "Font", all);
            put(&mut value, "Resources", resources);
        }
        self.set(number, Some(value));
        self.document.collect();
    }
}

fn gap_before(drawing: &Drawing, line: &Line, run: usize) -> bool {
    let first = drawing.runs[run].first;
    first > line.letters.start && gap(&drawing.letters[first - 1], &drawing.letters[first]) == Gap::Space
}
/// How wide the spaces of a line are that are only a distance.
fn space_width(letters: &[Letter], unit: [f64; 2]) -> f64 {
    let all: Vec<f64> = letters.windows(2).filter(|w| gap(&w[0], &w[1]) == Gap::Space)
        .map(|w| dot(minus(minus(w[1].at, w[0].at), w[0].along), unit) / dot(unit, unit).max(1e-12)).collect();
    if all.is_empty() { 0.27 } else { all.iter().sum::<f64>() / all.len() as f64 }
}
