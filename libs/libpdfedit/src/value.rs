//! Makes values and writes them as text.
use alloc::{format, string::String, vec::Vec};
use libpdf::object::{File, Value};

pub type Pairs = Vec<(Vec<u8>, Value)>;

pub fn name(text: &str) -> Value {
    Value::Name(text.as_bytes().to_vec())
}
pub fn number(v: f64) -> Value {
    Value::Number(v)
}
pub fn numbers(all: &[f64]) -> Value {
    Value::Array(all.iter().map(|v| Value::Number(*v)).collect())
}
pub fn link(object: usize) -> Value {
    Value::Reference(object)
}
pub fn pairs<const N: usize>(all: [(&str, Value); N]) -> Pairs {
    all.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect()
}
pub fn dictionary<const N: usize>(all: [(&str, Value); N]) -> Value {
    Value::Dictionary(pairs(all), None)
}
/// Text that people read, in the encoding of the file format.
pub fn text(text: &str) -> Value {
    if text.is_ascii() {
        return Value::Text(text.as_bytes().to_vec());
    }
    Value::Text([0xfe, 0xff].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect())
}
pub fn read_text(value: &Value) -> String {
    let Value::Text(bytes) = value else { return String::new() };
    match bytes.as_slice() {
        [0xfe, 0xff, rest @ ..] => libpdf::font::cmap::text(rest),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        all => all.iter().map(|b| *b as char).collect(),
    }.replace("\r\n", "\n").replace('\r', "\n")
}

/// Sets an entry, or removes it with `Null`.
pub fn put(value: &mut Value, key: &str, new: Value) {
    let Value::Dictionary(pairs, _) = value else { return };
    let at = pairs.iter().position(|p| p.0 == key.as_bytes());
    match (at, new) {
        (Some(i), Value::Null) => {
            pairs.remove(i);
        }
        (Some(i), new) => pairs[i].1 = new,
        (None, Value::Null) => {}
        (None, new) => pairs.push((key.as_bytes().to_vec(), new)),
    }
}

/// A number as short as it can be.
pub fn digits(v: f64) -> String {
    let v = if v.is_finite() { v.clamp(-1e15, 1e15) } else { 0. };
    if v == (v as i64) as f64 {
        return format!("{}", v as i64);
    }
    let text = format!("{v:.5}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.into()
}

/// Writes a value. Streams get only their dictionary here.
pub fn write(file: &File, value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Null => out.extend(b"null"),
        Value::Number(v) => out.extend(digits(*v).bytes()),
        Value::Word(w) => out.extend(w),
        Value::Reference(n) => out.extend(format!("{n} {} R", file.generation(*n)).bytes()),
        Value::Name(n) => {
            out.push(b'/');
            for &c in n {
                if c > 32 && c < 127 && !b"()<>[]{}/%#".contains(&c) {
                    out.push(c);
                } else {
                    out.extend(format!("#{c:02X}").bytes());
                }
            }
        }
        Value::Text(t) => {
            out.push(b'(');
            for &c in t {
                match c {
                    b'(' | b')' | b'\\' => out.extend([b'\\', c]),
                    // Line ends would be read as one kind only.
                    b'\r' => out.extend(b"\\r"),
                    b'\n' => out.extend(b"\\n"),
                    c => out.push(c),
                }
            }
            out.push(b')');
        }
        Value::Array(all) => {
            out.push(b'[');
            for (i, v) in all.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write(file, v, out);
            }
            out.push(b']');
        }
        Value::Dictionary(pairs, stream) => {
            out.extend(b"<<");
            for (key, v) in pairs {
                if stream.is_some() && key == b"Length" {
                    continue;
                }
                write(file, &Value::Name(key.clone()), out);
                out.push(b' ');
                write(file, v, out);
                out.push(b'\n');
            }
            if let Some((_, len)) = stream {
                out.extend(format!("/Length {len}").bytes());
            }
            out.extend(b">>");
        }
    }
}
/// The whole object with its number.
pub fn write_object(file: &File, number: usize, value: &Value, out: &mut Vec<u8>) {
    out.extend(format!("{number} {} obj\n", file.generation(number)).bytes());
    write(file, value, out);
    if let Value::Dictionary(_, Some((start, len))) = value {
        out.extend(b"\nstream\n");
        out.extend(start.checked_add(*len).and_then(|end| file.data.get(*start..end)).unwrap_or(&[]));
        out.extend(b"\nendstream");
    }
    out.extend(b"\nendobj\n");
}
