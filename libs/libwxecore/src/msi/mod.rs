//! Declarative MSI file packages. Unknown installation actions fail in preflight.
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use compound::{long, word, Streams};
mod compound;
mod sequence;
pub use sequence::Preview;

pub fn preview(input: &[u8], show: impl FnOnce(Preview<'_>)) -> Option<()> {
    let db = compound::decode(input)?;
    show(sequence::preview(&db)?);
    Some(())
}
#[allow(dead_code)]
#[path = "../../../libzip/src/inflate.rs"]
mod inflate;
#[cfg(not(any(feature = "host", test)))]
pub mod install;
#[cfg(not(any(feature = "host", test)))]
pub(crate) mod worker;
#[cfg(not(feature = "host"))]
pub(crate) mod transaction;

pub struct Package {
    pub name: String,
    pub code: String,
    pub directory: String,
    pub files: Vec<(String, Vec<u8>)>,
}

fn checksum(bytes: &[u8]) -> u32 {
    let mut groups = bytes.chunks_exact(4);
    let sum = groups
        .by_ref()
        .fold(0, |s, w| s ^ u32::from_le_bytes(w.try_into().unwrap()));
    sum ^ groups.remainder().iter().fold(0, |s, &b| s << 8 | b as u32)
}

/// One CFFOLDER, no split cabinets, no external paths. File identifiers
/// select the corresponding MSI File rows and are never filesystem paths.
fn cabinet(b: &[u8]) -> Option<BTreeMap<&str, Vec<u8>>> {
    if b.get(..4)? != b"MSCF"
        || long(b, 8)? != b.len()
        || word(b, 26)? != 1
        || word(b, 30)? != 0
        || long(b, 16)? != 44
    {
        return None;
    }
    let count = word(b, 28)?;
    if !(1..=512).contains(&count) {
        return None;
    }
    let mut pos = long(b, 36)?;
    let files = b.get(44..pos)?;
    let mut payload = Vec::new();
    for _ in 0..word(b, 40)? {
        let sum = long(b, pos)? as u32;
        let n = word(b, pos + 4)?;
        let size = word(b, pos + 6)?;
        if !(1..=32768).contains(&size) || payload.len() + size > 8 * 1024 * 1024 {
            return None;
        }
        let block = b.get(pos + 8..pos + 8 + n)?;
        if sum != 0 && checksum(&b[pos + 4..pos + 8 + n]) != sum {
            return None;
        }
        match word(b, 42)? {
            0 if n == size => payload.extend_from_slice(block),
            1 => {
                // MSZIP retains the preceding 32 KiB dictionary. Supply it to the
                // bounded DEFLATE decoder as a non-final stored block.
                let history = &payload[payload.len().saturating_sub(32768)..];
                let len = history.len() as u16;
                let mut input = alloc::vec![0];
                input.extend_from_slice(&len.to_le_bytes());
                input.extend_from_slice(&(!len).to_le_bytes());
                input.extend_from_slice(history);
                input.extend_from_slice(block.strip_prefix(b"CK")?);
                let decoded = inflate::inflate_with_limit(&input, history.len() + size)?;
                if decoded.len() != history.len() + size {
                    return None;
                }
                payload.extend_from_slice(&decoded[history.len()..]);
            }
            _ => return None,
        }
        pos += 8 + n;
    }
    if pos != b.len() {
        return None;
    }
    let mut files = files;
    let mut out = BTreeMap::new();
    let mut offset = 0;
    for _ in 0..count {
        let n = long(files, 0)?;
        if long(files, 4)? != offset || word(files, 8)? != 0 {
            return None;
        }
        files = files.get(16..)?;
        let end = files.iter().position(|&x| x == 0)?;
        let id = core::str::from_utf8(&files[..end]).ok()?;
        if out
            .insert(id, payload.get(offset..offset + n)?.to_vec())
            .is_some()
        {
            return None;
        }
        files = &files[end + 1..];
        offset += n;
    }
    (files.is_empty() && offset == payload.len()).then_some(out)
}

fn safe(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 54
        && !name.starts_with(['.', ' '])
        && !name.ends_with(['.', ' '])
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b" ._-()+".contains(&c))
        && !matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

fn strings(db: &Streams) -> Option<Vec<&str>> {
    let pool = db.get("!_StringPool")?;
    let mut data = db.get("!_StringData")?.as_slice();
    if word(pool, 2)? != 0 || pool.len() % 4 != 0 || pool.len() > 65536 * 4 {
        return None;
    }
    let mut out = alloc::vec![""];
    for entry in pool[4..].chunks_exact(4) {
        let n = word(entry, 0)?;
        out.push(core::str::from_utf8(data.get(..n)?).ok()?);
        data = &data[n..];
    }
    data.is_empty().then_some(out)
}

/// Resolve each file-only component into a single new application tree.
/// The MSI Directory identifiers are references, never filesystem names.
fn targets<'a>(
    db: &Streams,
    pool: &[&'a str],
) -> Option<(String, BTreeMap<&'a str, (String, &'a str)>)> {
    let text = |b: &[u8], i: usize| pool.get(word(b, i)?).copied();
    let feature = db.get("!Feature")?;
    let links = db.get("!FeatureComponents")?;
    let comp = db.get("!Component")?;
    let count = comp.len() / 12;
    if !(1..=512).contains(&count)
        || comp.len() != count * 12
        || feature.len() != 16
        || word(feature, 2)? != 0
        || word(feature, 10)? != 0x8001
        || word(feature, 14)? != 0x8000
        || links.len() != count * 4
    {
        return None;
    }
    let mut members = BTreeMap::new();
    for row in 0..count {
        if word(links, 2 * row)? != word(feature, 0)?
            || members
                .insert(text(links, 2 * (count + row))?, ())
                .is_some()
        {
            return None;
        }
    }
    let dirs = db.get("!Directory")?;
    let rows = dirs.len() / 6;
    if rows > 1024 || rows * 6 != dirs.len() {
        return None;
    }
    let mut tree = BTreeMap::new();
    for r in 0..rows {
        let id = text(dirs, 2 * r)?;
        let parent = text(dirs, 2 * (rows + r))?;
        let name = text(dirs, 2 * (2 * rows + r))?;
        if id.is_empty() || tree.insert(id, (parent, name)).is_some() {
            return None;
        }
    }
    if tree.get("TARGETDIR") != Some(&("", "SourceDir"))
        || tree.get("ProgramFilesFolder") != Some(&("TARGETDIR", "."))
    {
        return None;
    }
    let mut root = None;
    let mut paths = BTreeMap::new();
    for r in 0..count {
        let id = text(comp, 2 * r)?;
        members.remove(id)?;
        if id.is_empty()
            || word(comp, 2 * (3 * count + r))? != 0x8000
            || word(comp, 2 * (4 * count + r))? != 0
        {
            return None;
        }
        let key = text(comp, 2 * (5 * count + r))?;
        let mut dir = text(comp, 2 * (2 * count + r))?;
        let mut parts = Vec::new();
        for _ in 0..16 {
            if dir == "ProgramFilesFolder" {
                break;
            }
            let &(parent, name) = tree.get(dir)?;
            if !safe(name) {
                return None;
            }
            parts.push(name);
            dir = parent;
        }
        if dir != "ProgramFilesFolder" {
            return None;
        }
        let base = parts.pop()?;
        if *root.get_or_insert(base) != base {
            return None;
        }
        parts.reverse();
        paths.insert(id, (parts.join("/"), key));
    }
    Some((root?.into(), paths))
}

fn product_code(code: &str) -> bool {
    code.len() == 38
        && code.starts_with('{')
        && code.ends_with('}')
        && code[1..37].bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn plan(db: &Streams) -> Option<Package> {
    for (key, value) in db {
        if !value.is_empty()
            && key.starts_with('!')
            && !matches!(
                key.as_str(),
                "!_Columns"
                    | "!_Tables"
                    | "!_StringData"
                    | "!_StringPool"
                    | "!Property"
                    | "!Directory"
                    | "!File"
                    | "!Component"
                    | "!Feature"
                    | "!FeatureComponents"
                    | "!MsiFileHash"
                    | "!Media"
                    | "!AdminExecuteSequence"
                    | "!AdminUISequence"
                    | "!InstallUISequence"
                    | "!AdvtExecuteSequence"
                    | "!InstallExecuteSequence"
            )
        {
            return None;
        }
    }
    let pool = strings(db)?;
    let text = |b: &[u8], i: usize| pool.get(word(b, i)?).copied();
    let props = db.get("!Property")?;
    if props.len() % 4 != 0 {
        return None;
    }
    let prop = |key: &str| {
        let i = (0..props.len() / 4).find(|&r| text(props, 2 * r) == Some(key))?;
        text(props, props.len() / 2 + 2 * i)
    };
    let name = prop("ProductName")?;
    let code = prop("ProductCode")?;
    if !safe(name) || !product_code(code) {
        return None;
    }
    let mut install = false;
    for step in sequence::steps(db, &pool)? {
        if !step.condition.is_empty() || step.order <= 0 {
            return None;
        }
        match step.name {
            "InstallFiles" => install = true,
            "CostInitialize" | "FileCost" | "CostFinalize" | "ValidateProductID"
            | "InstallValidate" | "InstallInitialize" | "ProcessComponents"
            | "UnpublishFeatures" | "RemoveFiles" | "RegisterUser" | "RegisterProduct"
            | "PublishFeatures" | "PublishProduct" | "InstallFinalize" => {}
            _ => return None,
        }
    }
    if !install {
        return None;
    }
    let (directory, paths) = targets(db, &pool)?;
    let mut missing = paths.clone();
    let media = db.get("!Media")?;
    if !matches!(media.len(), 12 | 14) || word(media, 0)? != 0x8001 {
        return None;
    }
    let cab = text(media, media.len() - 6)?.strip_prefix('#')?;
    if !safe(cab) {
        return None;
    }
    let mut data = cabinet(db.get(cab)?)?;
    let table = db.get("!File")?;
    let rows = data.len();
    let width = table.len() / rows;
    if !matches!(width, 18 | 20) || table.len() != width * rows {
        return None;
    }
    let last = if media.len() == 14 {
        long(media, 2)? ^ 0x80000000
    } else {
        word(media, 2)? ^ 0x8000
    };
    if last != rows {
        return None;
    }
    let mut seen = alloc::vec![false;rows];
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for r in 0..rows {
        let sequence = if width == 20 {
            long(table, 16 * rows + 4 * r)? ^ 0x80000000
        } else {
            word(table, 16 * rows + 2 * r)? ^ 0x8000
        };
        let visited = seen.get_mut(sequence.checked_sub(1)?)?;
        if *visited {
            return None;
        }
        *visited = true;
        let id = text(table, 2 * r)?;
        let file = text(table, 4 * rows + 2 * r)?;
        let owner = text(table, 2 * rows + 2 * r)?;
        let (subdir, key) = paths.get(owner)?;
        if key.is_empty() || *key == id {
            missing.remove(owner);
        }
        let path = if subdir.is_empty() {
            String::from(file)
        } else {
            alloc::format!("{subdir}/{file}")
        };
        if !safe(file)
            || path.len() > 220
            || files.iter().any(|(s, _)| s.eq_ignore_ascii_case(&path))
            || !matches!(
                word(table, 14 * rows + 2 * r)?,
                0 | 0x8000 | 0x8200 | 0xc000 | 0xc200
            )
        {
            return None;
        }
        let bytes = data.remove(id)?;
        if long(table, 6 * rows + 4 * r)? ^ 0x80000000 != bytes.len() {
            return None;
        }
        if let Some(hashes) = db.get("!MsiFileHash").filter(|h| !h.is_empty()) {
            if hashes.len() != rows * 20 {
                return None;
            }
            let i = (0..rows).find(|&i| text(hashes, 2 * i) == Some(id))?;
            let md5 = anyos_std::crypto::md5(&bytes);
            for j in 0..4 {
                if long(hashes, (4 + j * 4) * rows + i * 4)? ^ 0x80000000 != long(&md5, j * 4)? {
                    return None;
                }
            }
        }
        files.push((path, bytes));
    }
    if !missing.is_empty() {
        return None;
    }
    Some(Package {
        name: name.into(),
        code: code.into(),
        directory,
        files,
    })
}

pub fn parse(input: &[u8]) -> Option<Package> {
    plan(&compound::decode(input)?)
}
