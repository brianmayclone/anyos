//! The objects of a file.
use crate::filter;
use alloc::{vec, vec::Vec};
use core::cell::Cell;

/// Nesting of arrays, dictionaries, forms and page trees.
pub const DEEP: usize = 48;
const OBJECTS: usize = 1 << 20;
/// Bytes that all streams together may unpack to while a file is opened, and
/// again while a page is drawn.
const UNPACKED: usize = 256 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Number(f64),
    Name(Vec<u8>),
    Text(Vec<u8>),
    Array(Vec<Value>),
    Dictionary(Vec<(Vec<u8>, Value)>, Option<(usize, usize)>),
    Reference(usize),
    /// Operators, `true` and `false`.
    Word(Vec<u8>),
}
impl Value {
    pub fn is(&self, text: &str) -> bool {
        matches!(self, Value::Name(t) | Value::Word(t) if t == text.as_bytes())
    }
    pub fn number(&self) -> Option<f64> {
        if let Value::Number(n) = self { Some(*n) } else { None }
    }
    pub fn array(&self) -> &[Value] {
        if let Value::Array(a) = self { a } else { &[] }
    }
}

pub struct Lexer<'a> {
    pub data: &'a [u8],
    pub at: usize,
}
fn space(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn mark(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}
pub fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}
impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }
    pub fn peek(&self, ahead: usize) -> Option<u8> {
        self.data.get(self.at.checked_add(ahead)?).copied()
    }
    pub fn rest(&self) -> &'a [u8] {
        self.data.get(self.at..).unwrap_or(&[])
    }
    pub fn skip(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == b'%' {
                while self.peek(0).is_some_and(|c| c != 10 && c != 13) {
                    self.at += 1;
                }
            } else if space(c) {
                self.at += 1;
            } else {
                return;
            }
        }
    }
    fn regular(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.peek(0).is_some_and(|c| !space(c) && !mark(c)) {
            self.at += 1;
        }
        &self.data[start..self.at]
    }
    /// An integer without a sign, or nothing and no step forward.
    fn whole(&mut self) -> Option<usize> {
        let digits = self.rest().iter().take(10).take_while(|c| c.is_ascii_digit()).count();
        let value = self.rest()[..digits].iter().fold(0usize, |v, c| v * 10 + (c - b'0') as usize);
        self.at += digits;
        (digits > 0).then_some(value)
    }
    /// `12 0 R` and `12 0 obj` begin alike.
    fn pair(&mut self, word: &[u8]) -> Option<(usize, u16)> {
        let start = self.at;
        let mut read = || {
            let number = self.whole()?;
            let mut generation = 0;
            for last in [false, true] {
                let before = self.at;
                self.skip();
                if self.at == before {
                    return None;
                }
                if !last {
                    generation = self.whole()?.min(65535) as u16;
                }
            }
            self.rest().starts_with(word).then_some((number, generation))
        };
        let found = read();
        self.at = if found.is_some() { self.at + word.len() } else { start };
        found
    }
    pub fn value(&mut self, deep: usize) -> Option<Value> {
        self.skip();
        let c = self.peek(0)?;
        if deep > DEEP {
            return None;
        }
        Some(match c {
            b'[' => {
                self.at += 1;
                Value::Array(self.list(deep, b']')?)
            }
            b'<' if self.peek(1) == Some(b'<') => {
                self.at += 2;
                let mut items = self.list(deep, b'>')?.into_iter();
                let mut pairs = Vec::new();
                while let (Some(key), Some(value)) = (items.next(), items.next()) {
                    if let Value::Name(key) = key {
                        pairs.push((key, value));
                    }
                }
                Value::Dictionary(pairs, None)
            }
            b'/' => {
                self.at += 1;
                let raw = self.regular();
                let mut name = Vec::with_capacity(raw.len());
                let mut i = 0;
                while i < raw.len() {
                    let code = (raw[i] == b'#').then(|| Some(hex(*raw.get(i + 1)?)? << 4 | hex(*raw.get(i + 2)?)?)).flatten();
                    name.push(code.unwrap_or(raw[i]));
                    i += if code.is_some() { 3 } else { 1 };
                }
                Value::Name(name)
            }
            b'(' => Value::Text(self.text()),
            b'<' => {
                self.at += 1;
                let len = self.rest().iter().position(|c| *c == b'>').unwrap_or(self.rest().len());
                let text = filter::from_hex(&self.rest()[..len]);
                self.at = (self.at + len + 1).min(self.data.len());
                Value::Text(text)
            }
            b'0'..=b'9' | b'+' | b'-' | b'.' => {
                let start = self.at;
                if let Some((number, _)) = self.pair(b"R") {
                    if self.peek(0).is_none_or(|c| space(c) || mark(c)) {
                        return Some(Value::Reference(number));
                    }
                    self.at = start;
                }
                self.decimal()
            }
            _ if mark(c) => {
                self.at += 1;
                Value::Word(vec![c])
            }
            _ => match self.regular() {
                b"null" => Value::Null,
                word => Value::Word(word.to_vec()),
            },
        })
    }
    fn decimal(&mut self) -> Value {
        let (mut value, mut unit, mut minus, mut dot) = (0f64, 1f64, false, false);
        while let Some(c) = self.peek(0) {
            match c {
                b'-' => minus = true,
                b'+' => {}
                b'.' => dot = true,
                b'0'..=b'9' if dot => {
                    unit /= 10.;
                    value += (c - b'0') as f64 * unit;
                }
                b'0'..=b'9' => value = value * 10. + (c - b'0') as f64,
                _ => break,
            }
            self.at += 1;
        }
        // Later sums and products must stay finite.
        let value = if value < 1e30 { value } else { 0. };
        Value::Number(if minus { -value } else { value })
    }
    fn list(&mut self, deep: usize, end: u8) -> Option<Vec<Value>> {
        let mut items = Vec::new();
        loop {
            self.skip();
            match self.peek(0) {
                None => return Some(items),
                Some(c) if c == end => {
                    self.at += if end == b'>' && self.peek(1) == Some(b'>') { 2 } else { 1 };
                    return Some(items);
                }
                _ => {}
            }
            let item = self.value(deep + 1)?;
            if item.is("endobj") || item.is("endstream") {
                return None;
            }
            items.push(item);
        }
    }
    fn text(&mut self) -> Vec<u8> {
        let (mut out, mut open) = (Vec::new(), 0);
        while let Some(c) = self.peek(0) {
            self.at += 1;
            match c {
                b'(' => {
                    open += 1;
                    if open == 1 {
                        continue;
                    }
                }
                b')' => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(c) = self.peek(0) else { break };
                    self.at += 1;
                    match c {
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut code = (c - b'0') as u32;
                            for _ in 0..2 {
                                if let Some(c @ b'0'..=b'7') = self.peek(0) {
                                    code = code * 8 + (c - b'0') as u32;
                                    self.at += 1;
                                }
                            }
                            out.push(code as u8);
                        }
                        13 if self.peek(0) == Some(10) => self.at += 1,
                        10 | 13 => {}
                        c => out.push(c),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(c);
        }
        out
    }
}

pub fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

/// Reads a JPEG picture of this width and height: `0xAARRGGBB` for each point.
pub type Jpeg = fn(&[u8], usize, usize) -> Option<Vec<u32>>;

pub struct File {
    /// Set it before drawing. Without it these pictures are missing.
    pub jpeg: Option<Jpeg>,
    pub data: Vec<u8>,
    objects: Vec<Option<Value>>,
    /// Where each object begins in the file, and its generation. A later one wins.
    places: Vec<(usize, u16)>,
    pub root: Value,
    /// What the ends of the file say, the last one first in case of doubt.
    pub trailer: Vec<(Vec<u8>, Value)>,
    pub locked: bool,
    spent: Cell<usize>,
}
static NULL: Value = Value::Null;
impl File {
    /// The table of the file is not used: all objects are searched, the last
    /// one of each number counts. That also reads files whose table is damaged.
    pub fn open(data: Vec<u8>) -> Self {
        let mut file = File { jpeg: None, data: Vec::new(), objects: Vec::new(), places: Vec::new(), root: Value::Null, trailer: Vec::new(), locked: false, spent: Cell::new(0) };
        let mut packed = Vec::new();
        let mut l = Lexer::new(&data, 0);
        while let Some(c) = l.peek(0) {
            let begin = l.at;
            let begins = l.at == 0 || space(data[l.at - 1]) || data[l.at - 1] == b'j';
            if begins && c.is_ascii_digit() {
                if let Some((number, generation)) = l.pair(b"obj") {
                    let after = l.at;
                    let Some(mut value) = l.value(0) else {
                        l.at = after;
                        continue;
                    };
                    if let Value::Dictionary(_, stream) = &mut value {
                        l.skip();
                        if l.rest().starts_with(b"stream") {
                            *stream = Some((0, 0));
                        }
                    }
                    if matches!(value, Value::Dictionary(_, Some(_))) {
                        let part = file.stream(&mut l, &value);
                        if let Value::Dictionary(_, stream) = &mut value {
                            *stream = Some(part);
                        }
                        let kind = file.entry(&value, "Type");
                        if kind.is("XRef") {
                            file.trailer(&value);
                        } else if kind.is("ObjStm") {
                            packed.push((number, begin));
                        }
                    }
                    file.keep(number, value, (begin, generation));
                } else {
                    while l.peek(0).is_some_and(|c| c.is_ascii_digit()) {
                        l.at += 1;
                    }
                }
            } else if begins && l.rest().starts_with(b"trailer") {
                l.at += 7;
                if let Some(value) = l.value(0) {
                    file.trailer(&value);
                }
            } else if c == b'%' {
                l.skip();
            } else {
                l.at += 1;
            }
        }
        file.data = data;
        if !file.locked {
            for (number, begin) in packed {
                file.unfold(number, begin);
            }
        }
        if *file.entry(&file.root, "Pages") == Value::Null {
            let found = file.objects.iter().flatten().rev().find(|o| file.entry(o, "Type").is("Catalog")).cloned();
            file.root = found.unwrap_or(Value::Null);
        }
        file.spent.set(0);
        file
    }
    /// Where the bytes of a stream lie; `l` stands at `stream` and then behind them.
    fn stream(&self, l: &mut Lexer, dictionary: &Value) -> (usize, usize) {
        l.at += 6;
        for end in [13, 10] {
            if l.peek(0) == Some(end) {
                l.at += 1;
            }
        }
        let fits = |len: usize| {
            let mut behind = Lexer::new(l.data, l.at.checked_add(len)?);
            behind.skip();
            behind.rest().starts_with(b"endstream").then_some(len)
        };
        let told = self.entry(dictionary, "Length").number().filter(|n| *n >= 0.).and_then(|n| fits(n as usize));
        let len = told.or_else(|| find(l.rest(), b"endstream")).unwrap_or(l.rest().len());
        let start = l.at;
        l.at += len;
        (start, len)
    }
    fn keep(&mut self, number: usize, value: Value, place: (usize, u16)) {
        if number < OBJECTS {
            if number >= self.objects.len() {
                self.objects.resize(number + 1, None);
                self.places.resize(number + 1, (0, 0));
            }
            if self.objects[number].is_none() || place.0 >= self.places[number].0 {
                self.objects[number] = Some(value);
                self.places[number] = place;
            }
        }
    }
    /// One more than the highest number of an object.
    pub fn count(&self) -> usize {
        self.objects.len().max(1)
    }
    pub fn object(&self, number: usize) -> Option<&Value> {
        self.objects.get(number)?.as_ref()
    }
    pub fn generation(&self, number: usize) -> u16 {
        self.places.get(number).map_or(0, |p| p.1)
    }
    /// Sets or removes an object and gives back what was there.
    pub fn put(&mut self, number: usize, value: Option<Value>) -> Option<Value> {
        if number >= OBJECTS {
            return None;
        }
        if number >= self.objects.len() {
            self.objects.resize(number + 1, None);
            self.places.resize(number + 1, (0, 0));
        }
        core::mem::replace(&mut self.objects[number], value)
    }
    /// A number that no object has yet. Nothing if the file is full.
    pub fn free_number(&mut self) -> Option<usize> {
        let number = self.count();
        if number + 1 >= OBJECTS {
            return None;
        }
        self.put(number, Some(Value::Null));
        Some(number)
    }
    /// Keeps the bytes of a new stream; the result belongs into its dictionary.
    pub fn append(&mut self, bytes: &[u8]) -> (usize, usize) {
        let start = self.data.len();
        self.data.extend_from_slice(bytes);
        (start, bytes.len())
    }
    fn trailer(&mut self, dictionary: &Value) {
        if let Value::Dictionary(pairs, _) = dictionary {
            for (key, value) in pairs {
                if !matches!(key.as_slice(), b"Root" | b"Info" | b"ID" | b"Size" | b"Encrypt") {
                    continue;
                }
                self.trailer.retain(|t| t.0 != *key);
                self.trailer.push((key.clone(), value.clone()));
                match key.as_slice() {
                    b"Root" => self.root = value.clone(),
                    b"Encrypt" => self.locked = true,
                    _ => {}
                }
            }
        }
    }
    /// The objects in an object stream.
    fn unfold(&mut self, number: usize, begin: usize) {
        let Some(Some(stream)) = self.objects.get(number) else { return };
        let Some((data, None)) = self.unpack(stream) else { return };
        let limit = |key| self.entry(stream, key).number().unwrap_or(0.) as usize;
        let (count, first) = (limit("N").min(65536), limit("First"));
        let mut l = Lexer::new(&data, 0);
        for _ in 0..count {
            l.skip();
            let Some(number) = l.whole() else { return };
            l.skip();
            let Some(at) = l.whole() else { return };
            if let Some(value) = first.checked_add(at).and_then(|at| Lexer::new(&data, at).value(0)) {
                self.keep(number, value, (begin, 0));
            }
        }
    }
    pub fn follow<'a>(&'a self, mut value: &'a Value) -> &'a Value {
        for _ in 0..32 {
            let Value::Reference(number) = value else { return value };
            value = self.objects.get(*number).and_then(|o| o.as_ref()).unwrap_or(&NULL);
        }
        &NULL
    }
    pub fn named<'a>(&'a self, dictionary: &'a Value, key: &[u8]) -> &'a Value {
        let Value::Dictionary(pairs, _) = self.follow(dictionary) else { return &NULL };
        pairs.iter().find(|(k, _)| k == key).map_or(&NULL, |(_, v)| self.follow(v))
    }
    /// An entry as it is written, which may be a reference.
    pub fn raw<'a>(&'a self, dictionary: &'a Value, key: &str) -> &'a Value {
        let Value::Dictionary(pairs, _) = self.follow(dictionary) else { return &NULL };
        pairs.iter().find(|(k, _)| k == key.as_bytes()).map_or(&NULL, |(_, v)| v)
    }
    pub fn entry<'a>(&'a self, dictionary: &'a Value, key: &str) -> &'a Value {
        self.named(dictionary, key.as_bytes())
    }
    /// A number of a dictionary within limits.
    pub fn limited(&self, dictionary: &Value, key: &str, low: f64, high: f64, other: f64) -> f64 {
        self.entry(dictionary, key).number().unwrap_or(other).clamp(low, high)
    }
    pub fn numbers(&self, array: &Value, most: usize) -> Vec<f64> {
        self.follow(array).array().iter().take(most).map(|v| self.follow(v).number().unwrap_or(0.)).collect()
    }
    /// Unpacks a stream. The second part is the last filter, if it is one for pictures.
    pub fn unpack<'a>(&'a self, stream: &'a Value) -> Option<(Vec<u8>, Option<&'a Value>)> {
        let stream = self.follow(stream);
        let Value::Dictionary(_, Some((start, len))) = stream else { return None };
        self.unpack_bytes(stream, self.data.get(*start..start.checked_add(*len)?)?)
    }
    /// The same for bytes that lie elsewhere, as those of pictures within a page.
    pub fn unpack_bytes<'a>(&'a self, stream: &'a Value, data: &[u8]) -> Option<(Vec<u8>, Option<&'a Value>)> {
        let mut data = data.to_vec();
        let each = |key, short| match (self.entry(stream, key), self.entry(stream, short)) {
            (Value::Array(a), _) | (Value::Null, Value::Array(a)) => a.iter().map(|v| self.follow(v)).collect(),
            (Value::Null, Value::Null) => Vec::new(),
            (Value::Null, one) | (one, _) => vec![one],
        };
        // The file of an attachment also calls itself `F`, but is no name.
        let (mut filters, parameters) = (each("Filter", "F"), each("DecodeParms", "DP"));
        filters.retain(|f| matches!(f, Value::Name(_)));
        if filters.len() > 8 {
            return None;
        }
        for (i, how) in filters.iter().enumerate() {
            let left = UNPACKED.checked_sub(self.spent.get())?;
            data = match how {
                Value::Name(n) if matches!(n.as_slice(), b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW") => {
                    let raw = if n[0] == b'F' {
                        filter::inflate(&data, left)?
                    } else {
                        let early = parameters.get(i).and_then(|p| self.entry(p, "EarlyChange").number()) != Some(0.);
                        filter::from_lzw(&data, early, left)?
                    };
                    match parameters.get(i) {
                        Some(p) => {
                            let part = |key, high, other| self.limited(p, key, 1., high, other) as usize;
                            filter::predict(raw, part("Predictor", 15., 1.), part("Colors", 32., 1.), part("BitsPerComponent", 16., 8.), part("Columns", 1048576., 1.))?
                        }
                        None => raw,
                    }
                }
                Value::Name(n) if n == b"ASCIIHexDecode" || n == b"AHx" => filter::from_hex(&data),
                Value::Name(n) if n == b"ASCII85Decode" || n == b"A85" => filter::from_85(&data),
                Value::Name(n) if n == b"RunLengthDecode" || n == b"RL" => filter::from_runs(&data, left)?,
                _ if i + 1 == filters.len() => return Some((data, Some(how))),
                _ => return None,
            };
            self.spent.set(self.spent.get().saturating_add(data.len()));
        }
        Some((data, None))
    }
    pub fn start_drawing(&self) {
        self.spent.set(0);
    }
}
