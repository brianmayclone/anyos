//! Property lists, XML and binary.
use crate::read::{be32, be64, bytes, Error, Result};
use alloc::{string::String, vec::Vec};

const BAD: Error = Error::Damaged("property list");
const DEPTH: u32 = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Data(Vec<u8>),
    Integer(i64),
    Real(f64),
    Bool(bool),
    List(Vec<Value>),
    Dict(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Value::Text(s) = self { Some(s) } else { None }
    }
    pub fn data(&self) -> Option<&[u8]> {
        if let Value::Data(d) = self { Some(d) } else { None }
    }
    pub fn list(&self) -> &[Value] {
        if let Value::List(l) = self { l } else { &[] }
    }
}

pub fn parse(data: &[u8]) -> Result<Value> {
    if data.starts_with(b"bplist00") {
        return binary(data);
    }
    let text = core::str::from_utf8(data).map_err(|_| BAD)?;
    let mut xml = Xml { rest: text.trim_start_matches('\u{feff}') };
    loop {
        let (name, empty) = xml.tag()?;
        if name != "plist" {
            return xml.value(name, empty, 0);
        }
    }
}

struct Xml<'a> {
    rest: &'a str,
}

impl<'a> Xml<'a> {
    /// The next tag, without attributes, comments and declarations.
    fn tag(&mut self) -> Result<(&'a str, bool)> {
        loop {
            let start = self.rest.find('<').ok_or(BAD)?;
            let tail = &self.rest[start + 1..];
            let close = if tail.starts_with("!--") { "-->" } else { ">" };
            let end = tail.find(close).ok_or(BAD)?;
            self.rest = &tail[end + close.len()..];
            if tail.starts_with(['?', '!']) {
                continue;
            }
            let empty = tail[..end].ends_with('/');
            let name = tail[..end].trim_end_matches('/');
            return Ok((name.split_ascii_whitespace().next().ok_or(BAD)?, empty));
        }
    }
    /// Text up to the closing tag of the current element.
    fn content(&mut self) -> Result<&'a str> {
        let end = self.rest.find('<').ok_or(BAD)?;
        let text = &self.rest[..end];
        if !self.tag()?.0.starts_with('/') {
            return Err(BAD);
        }
        Ok(text)
    }
    fn value(&mut self, name: &str, empty: bool, depth: u32) -> Result<Value> {
        if depth > DEPTH {
            return Err(BAD);
        }
        Ok(match name {
            "true" | "false" => {
                if !empty {
                    self.content()?;
                }
                Value::Bool(name == "true")
            }
            "dict" => {
                let mut dict = Vec::new();
                while !empty {
                    match self.tag()? {
                        ("/dict", _) => break,
                        ("key", empty) => {
                            let key = if empty { String::new() } else { unescape(self.content()?)? };
                            let (name, empty) = self.tag()?;
                            dict.push((key, self.value(name, empty, depth + 1)?));
                        }
                        _ => return Err(BAD),
                    }
                }
                Value::Dict(dict)
            }
            "array" => {
                let mut list = Vec::new();
                while !empty {
                    let (name, empty) = self.tag()?;
                    if name == "/array" {
                        break;
                    }
                    list.push(self.value(name, empty, depth + 1)?);
                }
                Value::List(list)
            }
            "string" | "date" | "data" | "integer" | "real" => {
                let text = if empty { "" } else { self.content()? };
                match name {
                    "data" => Value::Data(base64(text)?),
                    "integer" => {
                        let t = text.trim();
                        Value::Integer(match t.strip_prefix("0x") {
                            Some(hex) => i64::from_str_radix(hex, 16).map_err(|_| BAD)?,
                            None => t.parse::<i128>().map_err(|_| BAD)? as i64,
                        })
                    }
                    "real" => Value::Real(text.trim().parse().map_err(|_| BAD)?),
                    _ => Value::Text(unescape(text)?),
                }
            }
            _ => return Err(BAD),
        })
    }
}

pub(crate) fn unescape(text: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(';').ok_or(BAD)? + at;
        let name = &rest[at + 1..end];
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = name.strip_prefix('#').ok_or(BAD)?;
                let code = match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                code.ok().and_then(char::from_u32).ok_or(BAD)?
            }
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub(crate) fn base64(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut hold, mut bits) = (0u32, 0);
    for b in text.bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b if b.is_ascii_whitespace() => continue,
            _ => return Err(BAD),
        };
        hold = hold << 6 | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((hold >> bits) as u8);
        }
    }
    Ok(out)
}

struct Binary<'a> {
    data: &'a [u8],
    offsets: &'a [u8],
    offset_size: usize,
    ref_size: usize,
    /// Objects may be shared. This bounds the work for hostile files.
    budget: u32,
}

fn number(data: &[u8]) -> Result<u64> {
    if data.is_empty() || data.len() > 8 {
        return Err(BAD);
    }
    Ok(data.iter().fold(0, |n, &b| n << 8 | b as u64))
}

fn binary(data: &[u8]) -> Result<Value> {
    let t = data.len().checked_sub(32).ok_or(BAD)?;
    let (offset_size, ref_size) = (data[t + 6] as usize, data[t + 7] as usize);
    let (count, top, table) = (be64(data, t + 8)?, be64(data, t + 16)?, be64(data, t + 24)?);
    let size = usize::try_from(count).ok().and_then(|n| n.checked_mul(offset_size)).ok_or(BAD)?;
    let offsets = bytes(data, usize::try_from(table).map_err(|_| BAD)?, size)?;
    Binary { data, offsets, offset_size, ref_size, budget: 1 << 20 }.object(top, 0)
}

impl Binary<'_> {
    fn object(&mut self, index: u64, depth: u32) -> Result<Value> {
        self.budget = self.budget.checked_sub(1).ok_or(BAD)?;
        if depth > DEPTH {
            return Err(BAD);
        }
        let slot = usize::try_from(index).ok().and_then(|i| i.checked_mul(self.offset_size)).ok_or(BAD)?;
        let mut at = usize::try_from(number(bytes(self.offsets, slot, self.offset_size)?)?).map_err(|_| BAD)?;
        let data = self.data;
        let marker = bytes(data, at, 1)?[0];
        at += 1;
        let mut len = (marker & 15) as usize;
        if matches!(marker >> 4, 4..=6 | 10 | 12 | 13) && len == 15 {
            let size = 1usize << (bytes(data, at, 1)?[0] & 15).min(4);
            len = usize::try_from(number(bytes(data, at + 1, size)?)?).map_err(|_| BAD)?;
            at += 1 + size;
        }
        Ok(match marker >> 4 {
            0 if marker == 8 || marker == 9 => Value::Bool(marker == 9),
            1 if len == 4 => Value::Integer(be64(data, at + 8)? as i64),
            1 | 8 => {
                let size = if marker >> 4 == 8 { len + 1 } else { 1 << len.min(4) };
                Value::Integer(number(bytes(data, at, size)?)? as i64)
            }
            2 if len == 2 => Value::Real(f32::from_bits(be32(data, at)?) as f64),
            2 | 3 if len == 3 => Value::Real(f64::from_bits(be64(data, at)?)),
            4 => Value::Data(bytes(data, at, len)?.to_vec()),
            5 => Value::Text(bytes(data, at, len)?.iter().map(|&b| b as char).collect()),
            6 => {
                let raw = bytes(data, at, len.checked_mul(2).ok_or(BAD)?)?;
                let units = raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
                Value::Text(char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect())
            }
            10 | 12 => {
                let refs = self.references(at, len)?;
                Value::List(refs.into_iter().map(|r| self.object(r, depth + 1)).collect::<Result<_>>()?)
            }
            13 => {
                let refs = self.references(at, len.checked_mul(2).ok_or(BAD)?)?;
                let mut dict = Vec::with_capacity(len);
                for i in 0..len {
                    let Value::Text(key) = self.object(refs[i], depth + 1)? else { return Err(BAD) };
                    dict.push((key, self.object(refs[len + i], depth + 1)?));
                }
                Value::Dict(dict)
            }
            _ => return Err(BAD),
        })
    }
    fn references(&self, at: usize, n: usize) -> Result<Vec<u64>> {
        let raw = bytes(self.data, at, n.checked_mul(self.ref_size).ok_or(BAD)?)?;
        if self.ref_size == 0 {
            return Err(BAD);
        }
        raw.chunks_exact(self.ref_size).map(number).collect()
    }
}
