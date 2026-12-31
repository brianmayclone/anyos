//! Fonts in the older format of PostScript: a text with an encrypted part.
use super::strokes::{self, Letter};
use crate::object::{find, hex, Lexer, Value};
use crate::tables::{NAMES, STANDARD};
use crate::Path;
use alloc::{collections::BTreeMap, vec::Vec};

fn decrypt(data: &[u8], mut key: u16, skip: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &c in data {
        out.push(c ^ (key >> 8) as u8);
        key = (c as u16).wrapping_add(key).wrapping_mul(52845).wrapping_add(22719);
    }
    out.drain(..skip.min(out.len()));
    out
}

pub struct Type1 {
    glyphs: BTreeMap<Vec<u8>, Vec<u8>>,
    common: Vec<Vec<u8>>,
    /// Names by code. Empty stands for the usual encoding.
    pub encoding: BTreeMap<usize, Vec<u8>>,
    matrix: [f64; 6],
}

impl Type1 {
    pub fn open(data: &[u8]) -> Option<Self> {
        // Files for Windows have a head of six bytes before each part.
        let mut joined = Vec::new();
        let mut rest = data;
        while let [0x80, kind @ (1 | 2), a, b, c, d, more @ ..] = rest {
            let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            let _ = kind;
            joined.extend(more.get(..len).unwrap_or(more));
            rest = more.get(len..).unwrap_or(&[]);
        }
        let data = if joined.is_empty() { data } else { &joined };
        let split = find(data, b"eexec")? + 5;
        let (head, mut secret) = data.split_at(split);
        while let [b' ' | b'\n' | b'\r' | b'\t', more @ ..] = secret {
            secret = more;
        }
        let digits = secret.len() > 4 && secret[..4].iter().all(|c| hex(*c).is_some());
        let private = if digits { decrypt(&crate::filter::from_hex(secret), 55665, 4) } else { decrypt(secret, 55665, 4) };
        let matrix = find(head, b"/FontMatrix").and_then(|at| Lexer::new(head, at + 11).value(0));
        let matrix = matrix.and_then(|v| v.array().iter().map(Value::number).collect::<Option<Vec<f64>>>());
        let mut font = Type1 {
            glyphs: BTreeMap::new(),
            common: Vec::new(),
            encoding: encoding(head),
            matrix: matrix.and_then(|m| m.try_into().ok()).unwrap_or([0.001, 0., 0., 0.001, 0., 0.]),
        };
        font.read(&private);
        (!font.glyphs.is_empty()).then_some(font)
    }

    fn read(&mut self, d: &[u8]) {
        let number = |at: usize| Lexer::new(d, at).value(0).and_then(|v| v.number()).unwrap_or(0.).max(0.) as usize;
        let extra = find(d, b"/lenIV").map_or(4, |at| number(at + 6));
        // `number` bytes follow after a word such as RD and one space.
        let part = |l: &mut Lexer| {
            let len = l.value(0)?.number().filter(|n| *n >= 0.)? as usize;
            l.value(0)?;
            let start = l.at + 1;
            let code = d.get(start..start.checked_add(len)?)?;
            l.at = start + len;
            Some(decrypt(code, 4330, extra))
        };
        let letters = find(d, b"/CharStrings").unwrap_or(d.len());
        if let Some(at) = find(&d[..letters], b"/Subrs") {
            let mut l = Lexer::new(&d[..letters], at + 6);
            while let Some(value) = l.value(0) {
                if value.is("dup") {
                    let Some(n) = l.value(0).and_then(|v| v.number()) else { continue };
                    let Some(code) = part(&mut l) else { break };
                    let n = n as usize;
                    if n < 65536 {
                        if self.common.len() <= n {
                            self.common.resize(n + 1, Vec::new());
                        }
                        self.common[n] = code;
                    }
                } else if value.is("ND") || value.is("|-") || value.is("def") {
                    break;
                }
            }
        }
        let mut l = Lexer::new(d, (letters + 12).min(d.len()));
        while let Some(value) = l.value(0) {
            match value {
                Value::Name(name) if self.glyphs.len() < 65536 => {
                    let Some(code) = part(&mut l) else { break };
                    self.glyphs.insert(name, code);
                }
                value if value.is("end") && !self.glyphs.is_empty() => break,
                _ => {}
            }
        }
    }

    pub fn has(&self, name: &[u8]) -> bool {
        self.glyphs.contains_key(name)
    }
    fn letter(&self, name: &[u8]) -> Option<Letter> {
        Some(strokes::type1(self.glyphs.get(name)?, &self.common))
    }
    /// Outline and width in units of the size.
    pub fn outline(&self, name: &[u8]) -> Option<(Path, f64)> {
        let mut letter = self.letter(name)?;
        if let Some((base, accent, x, y)) = letter.accent {
            let part = |code: usize| {
                let c = *STANDARD.get(code)?;
                let name = NAMES.iter().find(|n| n.1 == c && c != 0)?.0;
                self.letter(name.as_bytes()).map(|l| l.path)
            };
            letter.path.extend(part(base).unwrap_or_default());
            letter.path.extend(crate::draw::moved(&part(accent).unwrap_or_default(), [1., 0., 0., 1., x, y]));
        }
        Some((crate::draw::moved(&letter.path, self.matrix), letter.width.unwrap_or(0.) * self.matrix[0]))
    }
}

/// `dup 65 /A put`, or nothing if the font takes the usual encoding.
fn encoding(head: &[u8]) -> BTreeMap<usize, Vec<u8>> {
    let mut all = BTreeMap::new();
    let Some(at) = find(head, b"/Encoding") else { return all };
    let mut l = Lexer::new(head, at + 9);
    if l.value(0).is_some_and(|v| v.is("StandardEncoding")) {
        return all;
    }
    while let Some(value) = l.value(0) {
        if value.is("dup") {
            if let (Some(Value::Number(code)), Some(Value::Name(name))) = (l.value(0), l.value(0)) {
                all.insert(code as usize, name);
            }
        } else if value.is("def") || value.is("readonly") {
            break;
        }
    }
    all
}
