//! Fonts for new text: only the letters in use are put into the file, together
//! with a table that keeps the text readable for searching and copying.
use crate::value::{dictionary, link, name, number, numbers, pairs, Pairs};
use crate::Editor;
use alloc::{collections::{BTreeMap, BTreeSet}, format, rc::Rc, string::String, vec, vec::Vec};
use libpdf::font::truetype::TrueType;
use libpdf::object::Value;

/// The objects of a font in the file.
struct Written {
    top: usize,
    below: usize,
    unicode: usize,
    file: usize,
    about: usize,
    letters: BTreeMap<usize, char>,
}
/// Fonts of this session, by their place in [`Editor::text_fonts`].
#[derive(Default)]
pub struct Fonts {
    written: BTreeMap<usize, Written>,
}

/// Letters of one line that come from the same font.
pub struct Piece {
    pub font: usize,
    /// Glyphs, two bytes each.
    pub codes: Vec<u8>,
    pub width: f64,
}
pub struct Line {
    pub pieces: Vec<Piece>,
    pub width: f64,
}

/// Bytes with their tables: only the glyphs in `keep` have an outline.
pub fn smaller(font: &TrueType, keep: &BTreeSet<usize>) -> Vec<u8> {
    let mut all = keep.clone();
    let mut waiting: Vec<usize> = keep.iter().copied().collect();
    while let Some(glyph) = waiting.pop() {
        waiting.extend(font.used_by(glyph).into_iter().filter(|g| all.insert(*g)));
    }
    let last = all.last().copied().unwrap_or(0).min(65534);
    let (mut glyf, mut loca, mut hmtx) = (Vec::new(), Vec::new(), Vec::new());
    for g in 0..=last {
        loca.extend((glyf.len() as u32).to_be_bytes());
        let mut width = 0;
        if all.contains(&g) {
            glyf.extend(font.place(g).unwrap_or(&[]));
            glyf.resize(glyf.len().next_multiple_of(4), 0);
            width = (font.advance(g).unwrap_or(0.) * font.units + 0.5) as u16;
        }
        hmtx.extend(width.to_be_bytes());
        // The side is what the outline says.
        hmtx.extend(font.place(g).and_then(|d| d.get(2..4)).filter(|_| all.contains(&g)).unwrap_or(&[0, 0]));
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    let count = (last + 1) as u16;
    let words = |all: &[u16]| all.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    let units = |v: f64| (v * font.units) as i16 as u16;
    let (up, down) = (units(font.ascent), units(font.descent));
    let mut head = words(&[1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 3, font.units as u16]);
    head.extend([0; 16]);
    head.extend(words(&[units(-1.), units(-1.), units(3.), units(2.), 0, 8, 2, 1, 0]));
    let hhea = words(&[1, 0, up, down, 0, units(3.), 0, 0, units(3.), 1, 0, 0, 0, 0, 0, 0, 0, count]);
    let maxp = words(&[1, 0, count, 2000, 200, 2000, 200, 1, 0, 0, 0, 0, 0, 0, 8, 4]);
    let tables: [(&[u8; 4], &[u8]); 7] = [(b"glyf", &glyf), (b"head", &head), (b"hhea", &hhea), (b"hmtx", &hmtx), (b"loca", &loca), (b"maxp", &maxp), (b"prep", &[])];
    let tables = &tables[..6];
    let sum = |data: &[u8]| data.chunks(4).fold(0u32, |s, c| {
        let mut word = [0; 4];
        word[..c.len()].copy_from_slice(c);
        s.wrapping_add(u32::from_be_bytes(word))
    });
    let mut out = words(&[1, 0, tables.len() as u16, 64, 2, tables.len() as u16 * 16 - 64]);
    let mut at = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, data) in tables {
        if *tag == b"head" {
            head_at = at;
        }
        out.extend(*tag);
        for v in [sum(data), at as u32, data.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        out.extend(*data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let whole = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&whole.to_be_bytes());
    out
}

impl Editor {
    /// Fonts for new text, the first one that has a letter counts.
    fn text_fonts(&self) -> Vec<(usize, Rc<TrueType>)> {
        let s = &self.document.substitutes;
        [&s.sans[0], &s.symbols].into_iter().enumerate().filter_map(|(i, f)| Some((i, f.clone()?))).collect()
    }
    /// A letter that no font for new text has.
    pub fn unknown_letter(&self, text: &str) -> Option<char> {
        let fonts = self.text_fonts();
        text.chars().find(|c| !c.is_whitespace() && fonts.iter().all(|f| f.1.character(*c as usize) == 0))
    }
    fn letter(&self, fonts: &[(usize, Rc<TrueType>)], c: char) -> Option<(usize, usize, f64)> {
        let find = |c: char| fonts.iter().map(|(i, f)| (*i, f.character(c as usize), f)).find(|f| f.1 != 0);
        let (font, glyph, f) = find(c).or_else(|| find('?'))?;
        Some((font, glyph, f.advance(glyph).unwrap_or(0.5)))
    }

    /// Breaks text into lines of this width, in units of the size.
    pub(crate) fn lines(&self, text: &str, width: f64) -> Vec<Line> {
        let fonts = self.text_fonts();
        let mut out = Vec::new();
        for row in text.split('\n') {
            // Where each line begins, and what is left out between two.
            let letters: Vec<(char, (usize, usize, f64))> = row.chars().map(|c| if c == '\t' { ' ' } else { c })
                .filter(|c| !c.is_control()).filter_map(|c| Some((c, self.letter(&fonts, c)?))).collect();
            let mut start = 0;
            loop {
                let (mut end, mut used, mut space) = (start, 0., None);
                while end < letters.len() {
                    let (c, (_, _, w)) = letters[end];
                    if used + w > width && end > start && c != ' ' {
                        break;
                    }
                    used += w;
                    end += 1;
                    if c == ' ' || c == '-' {
                        space = Some(end);
                    }
                }
                if end < letters.len() {
                    end = space.unwrap_or(end);
                }
                let mut line = Line { pieces: Vec::new(), width: 0. };
                for (_, (font, glyph, w)) in &letters[start..end] {
                    if line.pieces.last().is_none_or(|p| p.font != *font) {
                        line.pieces.push(Piece { font: *font, codes: Vec::new(), width: 0. });
                    }
                    let piece = line.pieces.last_mut().unwrap();
                    piece.codes.extend((*glyph as u16).to_be_bytes());
                    piece.width += w;
                    line.width += w;
                }
                out.push(line);
                start = end;
                if start >= letters.len() {
                    break;
                }
            }
        }
        out
    }

    /// Fonts for the resources of a form, with all letters of the text in them.
    pub(crate) fn write_fonts(&mut self, text: &str) -> Value {
        let fonts = self.text_fonts();
        let mut wanted: BTreeMap<usize, BTreeMap<usize, char>> = BTreeMap::new();
        for c in text.chars().chain(['?']) {
            let c = if c.is_whitespace() { ' ' } else { c };
            if let Some((font, glyph, _)) = self.letter(&fonts, c) {
                wanted.entry(font).or_default().insert(glyph, c);
            }
        }
        let mut names: Pairs = Vec::new();
        for (i, letters) in wanted {
            let Some((_, font)) = fonts.iter().find(|f| f.0 == i) else { continue };
            names.push((format!("F{i}").into_bytes(), link(self.write_font(i, font, letters))));
        }
        Value::Dictionary(names, None)
    }

    fn write_font(&mut self, i: usize, font: &TrueType, letters: BTreeMap<usize, char>) -> usize {
        let old = self.font.written.remove(&i);
        // After taking a step back the font may be gone from the file.
        let old = old.filter(|w| *self.object(w.top) != Value::Null);
        let mut w = old.unwrap_or_else(|| {
            let mut new = || self.add(Value::Null);
            Written { top: new(), below: new(), unicode: new(), file: new(), about: new(), letters: BTreeMap::new() }
        });
        let count = w.letters.len();
        w.letters.extend(letters);
        // Whether the file has the font as it was written last.
        let same = count == w.letters.len() && self.object(w.top) != &Value::Null && self.mark(w.below) == Some(count);
        if !same {
            let title = format!("ANYPDF+anyOS{}", ["Sans", "Symbols"][i.min(1)]);
            let keep: BTreeSet<usize> = w.letters.keys().copied().collect();
            let data = smaller(font, &keep);
            let file = self.stream(pairs([("Length1", number(data.len() as f64))]), &data);
            self.set(w.file, Some(file));
            let thousand = |v: f64| number((v * 1000.) as i64 as f64);
            self.set(w.about, Some(dictionary([
                ("Type", name("FontDescriptor")), ("FontName", name(&title)), ("Flags", number(4.)),
                ("FontBBox", numbers(&[-1000., -1000., 3000., 2000.])), ("ItalicAngle", number(0.)), ("Ascent", thousand(font.ascent)),
                ("Descent", thousand(font.descent)), ("CapHeight", number(700.)), ("StemV", number(80.)), ("FontFile2", link(w.file)),
            ])));
            let widths = w.letters.keys().flat_map(|g| [number(*g as f64), Value::Array(vec![number((font.advance(*g).unwrap_or(0.5) * 100000.) as i64 as f64 / 100.)])]).collect();
            self.set(w.below, Some(dictionary([
                ("Type", name("Font")), ("Subtype", name("CIDFontType2")), ("BaseFont", name(&title)),
                ("CIDSystemInfo", dictionary([("Registry", crate::value::text("Adobe")), ("Ordering", crate::value::text("Identity")), ("Supplement", number(0.))])),
                ("DW", number(1000.)), ("W", Value::Array(widths)), ("FontDescriptor", link(w.about)), ("CIDToGIDMap", name("Identity")),
            ])));
            let table = table(&w.letters);
            let table = self.stream(Vec::new(), table.as_bytes());
            self.set(w.unicode, Some(table));
            self.set(w.top, Some(dictionary([
                ("Type", name("Font")), ("Subtype", name("Type0")), ("BaseFont", name(&title)), ("Encoding", name("Identity-H")),
                ("DescendantFonts", Value::Array(vec![link(w.below)])), ("ToUnicode", link(w.unicode)),
            ])));
        }
        let top = w.top;
        self.font.written.insert(i, w);
        top
    }
    /// How many letters the font in the file has.
    fn mark(&self, below: usize) -> Option<usize> {
        Some(self.document.file().entry(self.object(below), "W").array().len() / 2)
    }
}

fn table(letters: &BTreeMap<usize, char>) -> String {
    let mut out = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /anyOS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    let all: Vec<_> = letters.iter().collect();
    for part in all.chunks(100) {
        out += &format!("{} beginbfchar\n", part.len());
        for (glyph, c) in part {
            let mut units = [0; 2];
            let text: String = c.encode_utf16(&mut units).iter().map(|u| format!("{u:04X}")).collect();
            out += &format!("<{glyph:04X}> <{text}>\n");
        }
        out += "endbfchar\n";
    }
    out + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
}
