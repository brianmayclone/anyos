//! Tables from codes to characters, written as small programs.
use crate::object::{Lexer, Value};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// Codes that one table may assign.
const MOST: usize = 1 << 17;

#[derive(Default)]
pub struct CodeMap {
    /// Length in bytes, first and last code.
    spaces: Vec<(usize, u32, u32)>,
    /// First and last code, number of the first glyph.
    ranges: Vec<(u32, u32, u32)>,
    texts: BTreeMap<u32, String>,
    pub vertical: bool,
}

fn code(v: &Value) -> Option<(usize, u32)> {
    let Value::Text(t) = v else { return None };
    (1..=4).contains(&t.len()).then(|| (t.len(), t.iter().fold(0, |c, b| c << 8 | *b as u32)))
}
/// Text in UTF-16 with the high byte first.
pub fn text(bytes: &[u8]) -> String {
    let units = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
    char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).filter(|c| *c != '\0').collect()
}

impl CodeMap {
    /// Two bytes are the number of the glyph.
    pub fn identity(vertical: bool) -> Self {
        CodeMap { spaces: Vec::from([(2, 0, 0xffff)]), ranges: Vec::from([(0, 0xffff, 0)]), vertical, ..Default::default() }
    }
    pub fn read(data: &[u8]) -> Self {
        let mut map = CodeMap::default();
        let mut l = Lexer::new(data, 0);
        let mut given: Vec<Value> = Vec::new();
        while let Some(value) = l.value(0) {
            let Value::Word(word) = &value else {
                if given.len() < 1024 {
                    given.push(value);
                }
                continue;
            };
            match word.as_slice() {
                b"endcodespacerange" => {
                    for p in given.chunks_exact(2) {
                        if let (Some((len, low)), Some((_, high))) = (code(&p[0]), code(&p[1])) {
                            map.spaces.push((len, low, high));
                        }
                    }
                }
                b"endcidrange" => {
                    for p in given.chunks_exact(3) {
                        if let (Some(low), Some(high), Some(n)) = (code(&p[0]), code(&p[1]), p[2].number()) {
                            map.ranges.push((low.1, high.1, n.max(0.) as u32));
                        }
                    }
                }
                b"endcidchar" => {
                    for p in given.chunks_exact(2) {
                        if let (Some(at), Some(n)) = (code(&p[0]), p[1].number()) {
                            map.ranges.push((at.1, at.1, n.max(0.) as u32));
                        }
                    }
                }
                b"endbfchar" => {
                    for p in given.chunks_exact(2) {
                        if let (Some(at), Value::Text(t)) = (code(&p[0]), &p[1]) {
                            map.assign(at.1, text(t));
                        }
                    }
                }
                b"endbfrange" => {
                    for p in given.chunks_exact(3) {
                        map.range(&p[0], &p[1], &p[2]);
                    }
                }
                b"def" => {
                    if let [.., Value::Name(name), Value::Number(n)] = &given[..] {
                        if name == b"WMode" {
                            map.vertical = *n == 1.;
                        }
                    }
                }
                _ => {}
            }
            given.clear();
        }
        map
    }
    /// The bytes of a code.
    pub fn bytes(&self, code: u32) -> Option<Vec<u8>> {
        let len = self.spaces.iter().find(|s| (s.1..=s.2).contains(&code)).map(|s| s.0)?;
        let bytes = code.to_be_bytes()[4 - len.min(4)..].to_vec();
        (self.next(&bytes) == (code, len)).then_some(bytes)
    }
    fn assign(&mut self, code: u32, text: String) {
        if self.texts.len() < MOST {
            self.texts.insert(code, text);
        }
    }
    fn range(&mut self, low: &Value, high: &Value, to: &Value) {
        let (Some((_, low)), Some((_, high))) = (code(low), code(high)) else { return };
        let count = high.saturating_sub(low).min(0xffff) as usize + 1;
        match to {
            Value::Array(all) => {
                for (i, one) in all.iter().take(count).enumerate() {
                    if let Value::Text(t) = one {
                        self.assign(low + i as u32, text(t));
                    }
                }
            }
            // The last character counts up.
            Value::Text(t) => {
                // A range may begin at 0, which stands for no character.
                let first = text(t);
                let zero = t.len() >= 2 && t.ends_with(&[0, 0]);
                let (before, last) = match first.chars().last().filter(|_| !zero) {
                    Some(last) => (&first[..first.len() - last.len_utf8()], last),
                    None if zero => (&first[..], '\0'),
                    None => return,
                };
                for i in 0..count as u32 {
                    if self.texts.len() >= MOST {
                        return;
                    }
                    if let Some(c) = char::from_u32(last as u32 + i).filter(|c| *c != '\0') {
                        let mut text = String::from(before);
                        text.push(c);
                        self.assign(low + i, text);
                    }
                }
            }
            _ => {}
        }
    }
    /// The next code and its length in bytes.
    pub fn next(&self, bytes: &[u8]) -> (u32, usize) {
        let mut value = 0;
        for (i, b) in bytes.iter().take(4).enumerate() {
            value = value << 8 | *b as u32;
            let inside = |s: &(usize, u32, u32)| {
                s.0 == i + 1 && (0..=i).all(|n| (s.1 >> (8 * n) & 255..=s.2 >> (8 * n) & 255).contains(&(value >> (8 * n) & 255)))
            };
            if self.spaces.iter().any(inside) {
                return (value, i + 1);
            }
        }
        let len = self.spaces.iter().map(|s| s.0).min().unwrap_or(2).min(bytes.len().max(1));
        (bytes.iter().take(len).fold(0, |c, b| c << 8 | *b as u32), len)
    }
    /// The number of the glyph for a code.
    pub fn glyph(&self, code: u32) -> usize {
        self.ranges.iter().rev().find(|r| (r.0..=r.1).contains(&code)).map_or(0, |r| r.2.saturating_add(code - r.0) as usize)
    }
    pub fn text(&self, code: u32) -> Option<&str> {
        self.texts.get(&code).map(|t| t.as_str())
    }
    pub fn codes(&self) -> impl Iterator<Item = (u32, &str)> {
        self.texts.iter().map(|(c, t)| (*c, t.as_str()))
    }
}
