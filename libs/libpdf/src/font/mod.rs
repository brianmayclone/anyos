//! The fonts of a page: from the codes of a text to outlines, widths and
//! characters. Fonts that the file does not contain are drawn with
//! [`Substitutes`], scaled to the widths the file asks for.
pub mod cff;
pub mod cmap;
pub mod strokes;
pub mod truetype;
pub mod type1;

use crate::object::{File, Value};
use crate::tables::*;
use crate::{draw::moved, Path};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use cff::Cff;
use cmap::CodeMap;
use core::cell::RefCell;
use truetype::TrueType;
use type1::Type1;

/// Fonts for text whose own font is not in the file. An empty one is left out.
#[derive(Default)]
pub struct Substitutes {
    /// Regular, bold, italic and bold italic.
    pub sans: [Option<Rc<TrueType>>; 4],
    pub serif: [Option<Rc<TrueType>>; 4],
    pub mono: [Option<Rc<TrueType>>; 4],
    /// Asked for characters that the others lack.
    pub symbols: Option<Rc<TrueType>>,
}
/// A TrueType file for [`Substitutes`].
pub fn load(data: Vec<u8>) -> Option<Rc<TrueType>> {
    TrueType::open(data).map(Rc::new)
}

enum Program {
    TrueType(TrueType),
    Cff(Cff),
    Type1(Type1),
    /// Letters drawn with commands of the page.
    Drawn { matrix: [f64; 6] },
    /// Not in the file, or in a form that cannot be read.
    Missing,
}

/// One letter ready to draw.
#[derive(Clone)]
pub struct Glyph {
    /// In units of the size.
    pub path: Rc<Path>,
    pub width: f64,
    pub text: String,
}

pub struct Font {
    program: Program,
    /// Names by code, from the file or its usual encoding.
    names: BTreeMap<usize, Vec<u8>>,
    base: Option<&'static [u16; 256]>,
    symbolic: bool,
    pub to_unicode: Option<CodeMap>,
    /// Codes of several bytes, for fonts with many glyphs.
    codes: Option<CodeMap>,
    glyph_map: Option<Vec<u8>>,
    widths: BTreeMap<usize, f64>,
    usual_width: f64,
    pub name: String,
    pub bold: bool,
    pub italic: bool,
    pub serif: bool,
    pub mono: bool,
    pub ascent: f64,
    pub descent: f64,
    /// The file has the outlines.
    pub embedded: bool,
    /// The table for the codes is one that this reader does not know.
    pub unknown_codes: bool,
    known: RefCell<BTreeMap<u32, Glyph>>,
}

/// The character for the name of a glyph.
pub fn character(name: &[u8]) -> Option<String> {
    let name = core::str::from_utf8(name).ok()?;
    if let Ok(i) = NAMES.binary_search_by(|n| n.0.as_bytes().cmp(name.as_bytes())) {
        return char::from_u32(NAMES[i].1 as u32).map(spelled);
    }
    let digits = |text: &str| u32::from_str_radix(text, 16).ok().and_then(char::from_u32).filter(|c| *c as u32 >= 32);
    if let Some(rest) = name.strip_prefix("uni").filter(|r| r.len() >= 4 && r.is_ascii()) {
        return digits(&rest[..4]).map(spelled);
    }
    if let Some(c) = name.strip_prefix('u').filter(|r| (4..=6).contains(&r.len())).and_then(digits) {
        return Some(spelled(c));
    }
    // `a.alt` and `f_i` stand for the parts of the name.
    if let Some((first, _)) = name.split_once('.').filter(|p| !p.0.is_empty()) {
        return character(first.as_bytes());
    }
    if name.contains('_') {
        return name.split('_').map(|n| character(n.as_bytes())).collect();
    }
    None
}
/// Joined letters count as the letters they stand for.
fn spelled(c: char) -> String {
    match c {
        '\u{fb00}' => "ff".into(),
        '\u{fb01}' => "fi".into(),
        '\u{fb02}' => "fl".into(),
        '\u{fb03}' => "ffi".into(),
        '\u{fb04}' => "ffl".into(),
        c => String::from(c),
    }
}
fn name_of(c: u16) -> Option<&'static str> {
    NAMES.iter().filter(|n| n.1 == c && c != 0).map(|n| n.0).next()
}

impl Font {
    pub fn read(file: &File, font: &Value) -> Font {
        let kind = file.entry(font, "Subtype");
        let many = kind.is("Type0");
        let below = file.entry(font, "DescendantFonts").array().first().map_or(&Value::Null, |v| file.follow(v));
        let own = if many { below } else { font };
        let about = file.entry(own, "FontDescriptor");
        let name = match file.entry(font, "BaseFont") {
            Value::Name(n) => String::from_utf8_lossy(n).into_owned(),
            _ => String::new(),
        };
        // `ABCDEF+` marks a part of a font.
        let name = match name.split_once('+') {
            Some((tag, rest)) if tag.len() == 6 => String::from(rest),
            _ => name,
        };
        let flags = file.entry(about, "Flags").number().unwrap_or(0.) as u32;
        let lower = name.to_ascii_lowercase();
        let any = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let program = if kind.is("Type3") {
            let m = file.numbers(file.entry(font, "FontMatrix"), 6).try_into().unwrap_or([0.001, 0., 0., 0.001, 0., 0.]);
            Program::Drawn { matrix: m }
        } else {
            program(file, about)
        };
        let side = |key: &str, other: f64| match file.entry(about, key).number() {
            Some(v) if v != 0. && v.abs() < 3000. => v / 1000.,
            _ => other,
        };
        let unicode = file.unpack(file.entry(font, "ToUnicode")).map(|d| CodeMap::read(&d.0)).filter(|m| m.codes().next().is_some());
        let mut out = Font {
            embedded: !matches!(program, Program::Missing),
            program,
            names: BTreeMap::new(),
            base: None,
            symbolic: flags & 4 != 0,
            to_unicode: unicode,
            codes: None,
            glyph_map: None,
            widths: BTreeMap::new(),
            usual_width: 0.,
            bold: any(&["bold", "black", "heavy", "semibold", "demi"]) || flags & 1 << 18 != 0
                || file.entry(about, "FontWeight").number().is_some_and(|w| w >= 600.),
            italic: any(&["italic", "oblique", "slanted"]) || flags & 64 != 0,
            mono: any(&["courier", "mono", "consol", "typewriter"]) || flags & 1 != 0,
            serif: any(&["times", "serif", "roman", "georgia", "garamond", "cambria", "palatino", "bookman", "century", "cmr", "minion"]) && !any(&["sans"])
                || (flags & 2 != 0 && !any(&["arial", "helvetica", "sans"])),
            ascent: side("Ascent", 0.75).abs(),
            descent: -side("Descent", -0.22).abs(),
            name,
            unknown_codes: false,
            known: RefCell::new(BTreeMap::new()),
        };
        if many { out.read_many(file, font, below) } else { out.read_simple(file, font, about) }
        out
    }

    /// Up to 256 glyphs, one byte each.
    fn read_simple(&mut self, file: &File, font: &Value, about: &Value) {
        let encoding = file.entry(font, "Encoding");
        let table = |v: &Value| match v {
            v if v.is("WinAnsiEncoding") => Some(&WIN_ANSI),
            v if v.is("MacRomanEncoding") => Some(&MAC_ROMAN),
            v if v.is("StandardEncoding") => Some(&STANDARD),
            _ => None,
        };
        self.base = table(encoding).or_else(|| table(file.entry(encoding, "BaseEncoding")));
        let mut code = 0;
        for v in file.entry(encoding, "Differences").array().iter().take(1024) {
            match file.follow(v) {
                Value::Number(n) => code = *n as usize,
                Value::Name(n) => {
                    self.names.insert(code, n.clone());
                    code += 1;
                }
                _ => {}
            }
        }
        let plain = self.name.trim_start_matches("ITC");
        let (symbols, signs) = (plain.starts_with("Symbol"), plain.starts_with("ZapfDingbats") || plain.starts_with("Dingbats"));
        if !self.embedded {
            if symbols || signs {
                self.base = Some(if symbols { &SYMBOL } else { &DINGBATS });
            } else if self.base.is_none() {
                self.base = Some(&STANDARD);
            }
        }
        let first = file.entry(font, "FirstChar").number().unwrap_or(0.).max(0.) as usize;
        let scale = if let Program::Drawn { matrix } = self.program { matrix[0].abs() } else { 0.001 };
        let widths = file.entry(font, "Widths").array();
        for (i, v) in widths.iter().take(256).enumerate() {
            self.widths.insert(first + i, file.follow(v).number().unwrap_or(0.) * scale);
        }
        self.usual_width = file.entry(about, "MissingWidth").number().unwrap_or(0.) * scale;
        if widths.is_empty() && !matches!(self.program, Program::Drawn { .. }) {
            self.standard_widths(symbols, signs);
        }
    }

    /// The fourteen fonts that every reader knows come without widths.
    fn standard_widths(&mut self, symbols: bool, signs: bool) {
        if symbols || signs {
            let table = if symbols { &SYMBOL_WIDTHS } else { &DINGBATS_WIDTHS };
            self.widths.extend(table.iter().enumerate().map(|(i, w)| (i + 32, *w as f64 / 1000.)));
            return;
        }
        if self.embedded {
            return;
        }
        if self.mono {
            self.usual_width = 0.6;
            return;
        }
        let table = match (self.serif, self.bold, self.italic) {
            (false, false, _) => &HELVETICA,
            (false, true, _) => &HELVETICA_BOLD,
            (true, false, false) => &TIMES,
            (true, true, false) => &TIMES_BOLD,
            (true, false, true) => &TIMES_ITALIC,
            (true, true, true) => &TIMES_BOLD_ITALIC,
        };
        for code in 0..256 {
            let c = self.simple_character(code).and_then(|t| t.chars().next()).map_or(0, |c| c as u32);
            if let Some(i) = WIN_ANSI.iter().position(|w| *w as u32 == c && c != 0) {
                self.widths.insert(code, table[i - 32] as f64 / 1000.);
            }
        }
    }

    /// Fonts with more glyphs, whose codes have two bytes most of the time.
    fn read_many(&mut self, file: &File, font: &Value, below: &Value) {
        let encoding = file.entry(font, "Encoding");
        self.codes = Some(match encoding {
            Value::Name(n) if n == b"Identity-H" || n == b"Identity-V" => CodeMap::identity(n.ends_with(b"V")),
            Value::Dictionary(..) => file.unpack(encoding).map_or(CodeMap::identity(false), |d| CodeMap::read(&d.0)),
            other => {
                self.unknown_codes = *other != Value::Null;
                CodeMap::identity(false)
            }
        });
        self.glyph_map = file.unpack(file.entry(below, "CIDToGIDMap")).map(|d| d.0);
        self.usual_width = file.entry(below, "DW").number().unwrap_or(1000.) / 1000.;
        let mut all = file.entry(below, "W").array().iter().map(|v| file.follow(v));
        while let (Some(first), Some(second)) = (all.next(), all.next()) {
            let first = first.number().unwrap_or(0.).max(0.) as usize;
            if self.widths.len() > 1 << 17 {
                break;
            }
            if let Value::Array(list) = second {
                self.widths.extend(list.iter().enumerate().map(|(i, v)| (first.saturating_add(i), file.follow(v).number().unwrap_or(0.) / 1000.)));
            } else {
                let last = second.number().unwrap_or(0.) as usize;
                let width = all.next().and_then(|v| v.number()).unwrap_or(0.) / 1000.;
                self.widths.extend((first..=last.min(first.saturating_add(65535))).map(|i| (i, width)));
            }
        }
    }

    pub fn is_vertical(&self) -> bool {
        self.codes.as_ref().is_some_and(|c| c.vertical)
    }
    pub fn is_drawn(&self) -> Option<[f64; 6]> {
        if let Program::Drawn { matrix } = self.program { Some(matrix) } else { None }
    }
    pub fn next(&self, bytes: &[u8]) -> (u32, usize) {
        match &self.codes {
            Some(codes) => codes.next(bytes),
            None => (bytes.first().copied().unwrap_or(0) as u32, 1),
        }
    }
    /// The name of a drawn letter.
    pub fn glyph_name(&self, code: u32) -> Option<&[u8]> {
        self.names.get(&(code as usize)).map(|n| n.as_slice())
    }

    fn simple_character(&self, code: usize) -> Option<String> {
        if let Some(name) = self.names.get(&code) {
            return character(name);
        }
        if let Some(base) = self.base {
            return char::from_u32(*base.get(code)? as u32).filter(|c| *c != '\0').map(spelled);
        }
        match &self.program {
            Program::Type1(t) if !t.encoding.is_empty() => t.encoding.get(&code).and_then(|n| character(n)),
            Program::Cff(c) if c.has_encoding() => c.encoded(code).and_then(|g| c.name(g)).and_then(character),
            Program::TrueType(t) if self.symbolic || !t.has_map(3, 1) => None,
            _ => char::from_u32(*STANDARD.get(code)? as u32).filter(|c| *c != '\0').map(spelled),
        }
    }
    pub fn text(&self, code: u32) -> String {
        if let Some(text) = self.to_unicode.as_ref().and_then(|m| m.text(code)) {
            if !text.is_empty() {
                return text.chars().map(spelled).collect();
            }
        }
        if self.codes.is_none() {
            if let Some(text) = self.simple_character(code as usize) {
                return text;
            }
            // Without a table the codes themselves are the best guess.
            return char::from_u32(code).filter(|c| (' '..='~').contains(c)).map(String::from).unwrap_or_default();
        }
        String::new()
    }

    /// The bytes that show a character, if the font has it.
    pub fn bytes_for(&self, c: char, other: &Substitutes) -> Option<Vec<u8>> {
        let wanted = String::from(c);
        let shows = |code: u32| {
            if self.text(code) != wanted {
                return false;
            }
            let glyph = self.glyph(code, other);
            glyph.width > 0. && (c.is_whitespace() || !glyph.path.is_empty())
        };
        match &self.codes {
            None => (0..256).find(|code| shows(*code)).map(|code| Vec::from([code as u8])),
            Some(codes) => {
                let known = self.to_unicode.as_ref()?;
                known.codes().map(|c| c.0).filter(|code| shows(*code)).find_map(|code| codes.bytes(code))
            }
        }
    }

    pub fn glyph(&self, code: u32, other: &Substitutes) -> Glyph {
        if let Some(known) = self.known.borrow().get(&code) {
            return known.clone();
        }
        let text = self.text(code);
        let cid = self.codes.as_ref().map_or(code as usize, |c| c.glyph(code));
        let told = self.widths.get(&cid).copied();
        let (mut path, width) = self.outline(code as usize, cid);
        let mut found = told.or(width.filter(|_| self.usual_width == 0.)).unwrap_or(self.usual_width);
        if matches!(self.program, Program::Missing) {
            if let Some((shape, own)) = self.substitute(&text, other) {
                if told.is_none() && self.usual_width == 0. {
                    found = own;
                }
                // Letters keep their shape and are only made narrower or a little wider.
                let fit = if own > 0. && found > 0. { (found / own).clamp(0.5, 1.15) } else { 1. };
                path = moved(&shape, [fit, 0., 0., 1., (found - own * fit).max(0.) / 2., 0.]);
            }
        }
        let glyph = Glyph { path: Rc::new(path), width: found, text };
        self.known.borrow_mut().insert(code, glyph.clone());
        glyph
    }

    fn outline(&self, code: usize, cid: usize) -> (Path, Option<f64>) {
        let none = (Path::new(), None);
        match &self.program {
            Program::TrueType(t) => {
                let glyph = if self.codes.is_some() {
                    match &self.glyph_map {
                        Some(map) => truetype::u16at(map, cid * 2).unwrap_or(0),
                        None => cid,
                    }
                } else {
                    self.simple_glyph(t, code)
                };
                (t.outline(glyph), t.advance(glyph))
            }
            Program::Cff(c) => {
                let glyph = if self.codes.is_some() {
                    match &self.glyph_map {
                        Some(map) => truetype::u16at(map, cid * 2).unwrap_or(0),
                        None => c.numbered(cid),
                    }
                } else {
                    let named = self.code_name(code).and_then(|n| c.named(&n));
                    named.or_else(|| c.encoded(code).filter(|_| !self.names.contains_key(&code))).unwrap_or(0)
                };
                c.outline(glyph).map_or(none, |o| (o.0, Some(o.1)))
            }
            Program::Type1(t) => {
                let name = self.names.get(&code).cloned().or_else(|| if self.base.is_some() { self.code_name(code) } else { t.encoding.get(&code).cloned().or_else(|| self.code_name(code)) });
                name.filter(|n| t.has(n)).and_then(|n| t.outline(&n)).map_or(none, |o| (o.0, Some(o.1)))
            }
            _ => none,
        }
    }
    fn code_name(&self, code: usize) -> Option<Vec<u8>> {
        if let Some(name) = self.names.get(&code) {
            return Some(name.clone());
        }
        let own = match &self.program {
            Program::Cff(c) if self.base.is_none() && c.has_encoding() => return c.encoded(code).and_then(|g| c.name(g)).map(|n| n.to_vec()),
            _ => self.base.unwrap_or(&STANDARD),
        };
        name_of(*own.get(code)?).map(|n| n.as_bytes().to_vec())
    }
    fn simple_glyph(&self, t: &TrueType, code: usize) -> usize {
        let with_table = !self.names.is_empty() || self.base.is_some();
        if with_table && (!self.symbolic || !t.has_map(3, 0)) {
            let text = self.names.get(&code).and_then(|n| character(n)).or_else(|| self.simple_character(code));
            // Joined letters have a character of their own.
            let joined = self.names.get(&code).and_then(|n| NAMES.iter().find(|m| m.0.as_bytes() == &n[..])).map(|m| m.1 as usize);
            let c = joined.or_else(|| text.and_then(|t| t.chars().next()).map(|c| c as usize)).unwrap_or(0);
            let glyph = if c != 0 { t.character(c) } else { 0 };
            if glyph != 0 {
                return glyph;
            }
            if let Some(i) = MAC_ROMAN.iter().position(|m| *m as usize == c && c != 0) {
                let glyph = t.map(1, 0, i);
                if glyph != 0 {
                    return glyph;
                }
            }
            if let Some(glyph) = self.names.get(&code).and_then(|n| t.named(n).or_else(|| numbered(n))) {
                return glyph;
            }
        }
        [t.map(3, 0, code), t.map(3, 0, 0xf000 + code), t.map(1, 0, code), t.map(3, 1, code), t.map(0, 3, code)]
            .into_iter().find(|g| *g != 0).unwrap_or(0)
    }

    /// The same text in a font of the system: outline and width.
    fn substitute(&self, text: &str, other: &Substitutes) -> Option<(Path, f64)> {
        let family = if self.mono { &other.mono } else if self.serif { &other.serif } else { &other.sans };
        let cut = self.bold as usize + 2 * self.italic as usize;
        let near = [cut, cut & 1, 0].map(|i| family[i].as_ref());
        let fonts = near.into_iter().chain([other.sans[self.bold as usize].as_ref(), other.sans[0].as_ref(), other.symbols.as_ref()]);
        let fonts: Vec<_> = fonts.flatten().collect();
        let (mut path, mut width) = (Path::new(), 0.);
        for c in text.chars() {
            let (font, glyph) = fonts.iter().map(|f| (f, f.character(c as usize))).find(|f| f.1 != 0)?;
            let slanted = self.italic && family[cut].is_none();
            let mut outline = font.outline(glyph);
            if slanted {
                outline = moved(&outline, [1., 0., 0.2, 1., 0., 0.]);
            }
            path.extend(moved(&outline, [1., 0., 0., 1., width, 0.]));
            width += font.advance(glyph).unwrap_or(0.5);
        }
        (width > 0.).then_some((path, width))
    }
}

/// `g12` and `glyph12` are numbers of glyphs.
fn numbered(name: &[u8]) -> Option<usize> {
    let name = core::str::from_utf8(name).ok()?;
    name.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse().ok().filter(|_| name.starts_with('g'))
}

fn program(file: &File, about: &Value) -> Program {
    for key in ["FontFile2", "FontFile3", "FontFile"] {
        let Some((data, None)) = file.unpack(file.entry(about, key)) else { continue };
        // What a file says about its fonts is often wrong, their first bytes are not.
        let found = match data.get(..4) {
            Some([0, 1, 0, 0] | b"true" | b"OTTO" | b"ttcf") => match TrueType::open(data) {
                Some(font) => match font.cff {
                    Some((at, len)) => Cff::open(font.data[at..at + len].to_vec()).map(Program::Cff),
                    None => Some(Program::TrueType(font)),
                },
                None => None,
            },
            Some([1, 0, ..]) => Cff::open(data).map(Program::Cff),
            Some(_) => Type1::open(&data).map(Program::Type1),
            None => None,
        };
        if let Some(found) = found {
            return found;
        }
    }
    Program::Missing
}

/// What a font is called in a message.
pub fn shown_name(font: &Font) -> String {
    if font.name.is_empty() { String::from("?") } else { format!("{}", font.name) }
}
