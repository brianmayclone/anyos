//! Writes the file.
use crate::value::{digits, name, number, numbers, write, write_object};
use crate::Editor;
use alloc::{collections::BTreeSet, format, vec, vec::Vec};
use libpdf::object::{File, Lexer, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The file has a password.
    Locked,
    /// The written file could not be read again.
    Damaged,
}

/// Where the last table of the file is, and whether it is a stream.
fn last_table(data: &[u8]) -> Option<(usize, bool)> {
    let tail = data.len().saturating_sub(2048);
    let at = data[tail..].windows(9).rposition(|w| w == b"startxref")? + tail + 9;
    let place = Lexer::new(data, at).value(0)?.number().filter(|v| *v > 0.)? as usize;
    let rest = data.get(place..)?;
    if rest.starts_with(b"xref") {
        return Some((place, false));
    }
    // `12 0 obj << /Type /XRef`
    let head = &rest[..rest.len().min(4096)];
    let object = head.windows(3).take(32).position(|w| w == b"obj")? + 3;
    let table = Lexer::new(head, object).value(0)?;
    let Value::Dictionary(pairs, _) = table else { return None };
    pairs.iter().any(|p| p.0 == b"Type" && p.1.is("XRef")).then_some((place, true))
}

/// Entries of the table: number, place and generation. Place 0 is a removed object.
type Places = Vec<(usize, usize, u16)>;

fn table(places: &Places, trailer: Vec<(Vec<u8>, Value)>, file: &File, out: &mut Vec<u8>) {
    let start = out.len();
    out.extend(b"xref\n");
    let mut i = 0;
    while i < places.len() {
        let count = (i..places.len()).take_while(|k| places[*k].0 == places[i].0 + k - i).count();
        out.extend(format!("{} {count}\n", places[i].0).bytes());
        for (_, place, generation) in &places[i..i + count] {
            let kind = if *place == 0 { 'f' } else { 'n' };
            out.extend(format!("{place:010} {generation:05} {kind} \n").bytes());
        }
        i += count;
    }
    out.extend(b"trailer\n");
    write(file, &Value::Dictionary(trailer, None), out);
    out.extend(format!("\nstartxref\n{start}\n%%EOF\n").bytes());
}

/// The same as a stream, for files that have their tables in that form.
fn stream_table(mut places: Places, own: usize, mut trailer: Vec<(Vec<u8>, Value)>, file: &File, out: &mut Vec<u8>) {
    let start = out.len();
    places.push((own, start, 0));
    places.sort_unstable();
    let mut index = Vec::new();
    let mut data = Vec::new();
    for (i, (n, place, generation)) in places.iter().enumerate() {
        if i == 0 || places[i - 1].0 + 1 != *n {
            index.extend([*n as f64, 0.]);
        }
        *index.last_mut().unwrap() += 1.;
        data.push((*place != 0) as u8);
        data.extend((*place as u64).to_be_bytes());
        data.extend(generation.to_be_bytes());
    }
    let packed = libzip::zlib::zlib_compress(&data);
    for (key, value) in [("Type", name("XRef")), ("W", numbers(&[1., 8., 2.])), ("Index", numbers(&index)), ("Filter", name("FlateDecode")), ("Length", number(packed.len() as f64))] {
        trailer.push((key.as_bytes().to_vec(), value));
    }
    out.extend(format!("{own} 0 obj\n").bytes());
    write(file, &Value::Dictionary(trailer, None), out);
    out.extend(b"\nstream\n");
    out.extend(packed);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{start}\n%%EOF\n").bytes());
}

fn trailer(file: &File, size: usize, before: Option<usize>) -> Vec<(Vec<u8>, Value)> {
    let mut all = vec![(b"Size".to_vec(), number(size as f64))];
    for key in ["Root", "Info", "ID"] {
        if let Some((_, value)) = file.trailer.iter().find(|t| t.0 == key.as_bytes()) {
            all.push((key.as_bytes().to_vec(), value.clone()));
        }
    }
    // The second part of the identity says which version this is.
    if let Some(Value::Array(parts)) = all.iter_mut().find(|t| t.0 == b"ID").map(|t| &mut t.1) {
        if let [_, Value::Text(second)] = &mut parts[..] {
            let mark = (file.data.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).to_be_bytes();
            second.iter_mut().zip(mark.iter().cycle()).for_each(|(a, b)| *a ^= b);
        }
    }
    if let Some(before) = before {
        all.push((b"Prev".to_vec(), number(before as f64)));
    }
    all
}

/// A complete file with all objects that lead somewhere.
pub fn whole(file: &File) -> Vec<u8> {
    let mut seen = BTreeSet::new();
    let mut waiting: Vec<&Value> = file.trailer.iter().filter(|t| t.0 != b"Encrypt" && t.0 != b"Prev").map(|t| &t.1).collect();
    // A damaged file may not say where it begins.
    let root = (1..file.count()).rev().find(|n| file.object(*n).is_some_and(|o| file.entry(o, "Type").is("Catalog")));
    let start = root.map(Value::Reference).filter(|_| !file.trailer.iter().any(|t| t.0 == b"Root"));
    waiting.extend(&start);
    while let Some(value) = waiting.pop() {
        match value {
            Value::Reference(n) => {
                if let (Some(object), true) = (file.object(*n), seen.insert(*n)) {
                    waiting.push(object);
                }
            }
            Value::Array(all) => waiting.extend(all),
            Value::Dictionary(pairs, _) => waiting.extend(pairs.iter().map(|p| &p.1)),
            _ => {}
        }
    }
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut places: Places = vec![(0, 0, 65535)];
    for n in seen {
        let Some(value) = file.object(n) else { continue };
        if n == 0 {
            continue;
        }
        places.push((n, out.len(), file.generation(n)));
        write_object(file, n, value, &mut out);
    }
    let size = places.last().map_or(1, |p| p.0 + 1);
    let mut trailer = trailer(file, size, None);
    if let Some(start) = &start {
        trailer.push((b"Root".to_vec(), start.clone()));
    }
    table(&places, trailer, file, &mut out);
    out
}

impl Editor {
    /// The bytes of the file with all changes. The original ones come first and
    /// are untouched, unless the file was damaged: then it is written anew.
    pub fn save(&self) -> Result<Vec<u8>, Problem> {
        if self.document.is_locked() {
            return Err(Problem::Locked);
        }
        let file = self.document.file();
        let old = &file.data[..self.original];
        let changed: Vec<usize> = self.first.iter().filter(|(n, v)| file.object(**n) != v.as_ref()).map(|(n, _)| *n).collect();
        let out = match last_table(old) {
            _ if changed.is_empty() => old.to_vec(),
            Some((before, as_stream)) => {
                let mut out = old.to_vec();
                if !matches!(out.last(), Some(b'\n' | b'\r')) {
                    out.push(b'\n');
                }
                let mut places: Places = Vec::new();
                for n in changed {
                    match file.object(n) {
                        Some(value) => {
                            places.push((n, out.len(), file.generation(n)));
                            write_object(file, n, value, &mut out);
                        }
                        // Something that was made and taken back again leaves no trace.
                        None if self.first[&n].is_some() => places.push((n, 0, file.generation(n).saturating_add(1))),
                        None => {}
                    }
                }
                let size = file.count().max(self.size(old));
                if as_stream {
                    stream_table(places, size, trailer(file, size + 1, Some(before)), file, &mut out);
                } else {
                    table(&places, trailer(file, size, Some(before)), file, &mut out);
                }
                out
            }
            None => whole(file),
        };
        self.check(&out)?;
        Ok(out)
    }
    /// The size that the tables before give, which may count objects that are gone.
    fn size(&self, _old: &[u8]) -> usize {
        let told = self.document.file().trailer.iter().find(|t| t.0 == b"Size").and_then(|t| t.1.number()).unwrap_or(0.);
        told.clamp(0., 1e7) as usize
    }
    /// Reads the new file before anyone relies on it.
    fn check(&self, data: &[u8]) -> Result<(), Problem> {
        let again = libpdf::Document::open(data.to_vec()).ok_or(Problem::Damaged)?;
        let (a, b) = (again.pages(), self.document.pages());
        let same = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| digits(a.crop[2]) == digits(b.crop[2]) && a.rotation == b.rotation);
        if same { Ok(()) } else { Err(Problem::Damaged) }
    }
}
