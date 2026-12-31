//! Declarative MSI file packages. Unknown installation actions fail in preflight.
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use compound::{long, word, Streams};
mod appsearch;
mod assembly;
mod compound;
mod deferred;
mod duplicate;
mod environment;
mod folders;
pub use folders::use_profile;
mod font;
mod installshield;
mod lifecycle;
mod media;
mod metadata;
mod native_image;
mod options;
mod pe_checksum;
#[cfg(test)]
mod pe_checksum_tests;
mod platform;
#[cfg(test)]
mod platform_tests;
mod properties;
mod registry;
#[cfg(test)]
mod preflight_tests;
mod resources;
mod schedule;
mod selfreg;
mod sequence;
mod shortcut;
mod signature;
mod tables;
mod type_libraries;
pub(crate) mod versioning;
pub mod stream;
pub use sequence::Preview;

pub fn preview(input: &[u8], show: impl FnOnce(Preview<'_>)) -> Option<()> {
    let db = compound::decode(input)?;
    show(sequence::preview(&db)?);
    Some(())
}
pub fn preview_with_properties(
    input: &[u8],
    line: &str,
    show: impl FnOnce(Preview<'_>),
) -> Option<()> {
    let db = compound::decode(input)?;
    preview_tables(&db, line, show)
}

// Count physical rows using the declared column widths, even for an MSI
// whose actions the transaction planner cannot yet execute.
fn table_rows(db: &Streams, name: &str) -> Option<usize> {
    let pool = strings(db)?;
    let width = table_width(db, &pool, name)?;
    let len = db.get(&alloc::format!("!{name}"))?.len();
    (len % width == 0).then_some(len / width)
}

fn table_width(db: &Streams, pool: &[&str], name: &str) -> Option<usize> {
    let table = pool.iter().position(|&s| s == name)?;
    let columns = db.get("!_Columns")?;
    if columns.len() % 8 != 0 {
        return None;
    }
    let count = columns.len() / 8;
    let (mut width, mut seen) = (0, 0u64);
    for i in 0..count {
        if word(columns, 2 * i)? != table {
            continue;
        }
        let number = word(columns, 2 * (count + i))? ^ 0x8000;
        let bit = 1u64.checked_shl(number.checked_sub(1)? as u32)?;
        if seen & bit != 0 {
            return None;
        }
        seen |= bit;
        let kind = word(columns, 2 * (3 * count + i))? ^ 0x8000;
        if name == "CustomAction" {
            let field = *pool.get(word(columns, 2 * (2 * count + i))?)?;
            let valid = match (number, field) {
                (1, "Action") | (3, "Source") | (4, "Target") => kind & 0x800 != 0,
                (2, "Type") => kind & 0x8ff == 2,
                (5, "ExtendedType") => kind & 0x8ff == 4,
                _ => false,
            };
            if !valid {
                return None;
            }
        }
        width += match kind & 0x8ff {
            2 => 2,
            4 => 4,
            _ if kind & 0x800 != 0 => 2,
            _ => return None,
        };
    }
    (width != 0 && seen & seen.wrapping_add(1) == 0).then_some(width)
}

// The optional fifth CustomAction field is a four-byte integer. Never
// guess from length: three old rows occupy the same space as two new ones.
fn action_width(db: &Streams, pool: &[&str]) -> Option<usize> {
    if !db.contains_key("!_Columns") {
        return Some(12);
    }
    table_width(db, pool, "CustomAction").filter(|w| matches!(w, 8 | 12))
}

fn preview_tables(
    db: &Streams,
    line: &str,
    show: impl FnOnce(Preview<'_>),
) -> Option<()> {
    let options = options::Options::parse(line).ok()?;
    show(sequence::with_options(db, &options)?);
    Some(())
}
#[allow(dead_code)]
#[path = "../../../libzip/src/inflate.rs"]
mod inflate;
#[cfg(not(any(feature = "host", test)))]
pub mod install;
#[cfg(not(feature = "host"))]
pub(crate) mod transaction;
#[cfg(not(feature = "host"))]
pub(crate) mod external;
#[cfg(not(feature = "host"))]
pub(crate) mod staged;
#[cfg(not(feature = "host"))]
pub(crate) mod scratch;
#[cfg(all(test, not(feature = "host")))]
#[path = "../../../libtls/src/crypto/sha256.rs"]
pub(crate) mod sha256;
#[cfg(not(feature = "host"))]
pub(crate) mod query;
#[cfg(any(test, not(feature = "host")))]
mod class_receipt;
#[cfg(not(feature = "host"))]
pub(crate) mod worker;
#[cfg(not(any(feature = "host", test)))]
pub(crate) mod service;

pub struct Package<T = Vec<u8>> {
    multi_root: bool,
    selfreg: Vec<String>,
    readonly: Vec<String>,
    fonts: Vec<font::Font>,
    services: Vec<String>,
    script: Vec<deferred::Action>,
    registry: Vec<registry::Value>,
    pub name: String,
    pub code: String,
    pub features: Vec<(String, bool)>,
    pub advertised: Vec<String>,
    /// Directory identifiers with a caller-selected path below C:.
    pub overrides: Vec<(String, String)>,
    /// SourceDir of the first installation, if registry rows name it.
    pub source: Option<String>,
    /// ALLUSERS from the command line, kept for repair and removal.
    pub scope: Option<String>,
    /// Registry rows of package actions, kept for repair and removal.
    rows: Vec<registry::Row>,
    pub directory: String,
    pub folders: Vec<String>,
    pub files: Vec<(String, T)>,
    /// How the files compare with ones that are already there.
    versions: Vec<(String, versioning::Rule)>,
    /// Shortcuts and their icons, written by the installer itself.
    pub generated: Vec<(String, Vec<u8>)>,
}

fn checksum(bytes: &[u8]) -> u32 {
    let mut groups = bytes.chunks_exact(4);
    let sum = groups
        .by_ref()
        .fold(0, |s, w| s ^ u32::from_le_bytes(w.try_into().unwrap()));
    sum ^ groups.remainder().iter().fold(0, |s, &b| s << 8 | b as u32)
}

#[cfg(wxe_native_lzx)]
extern "C" {
    fn wxe_msi_lzx_frame(
        state: *mut u32,
        bits: u32,
        data: *const u8,
        packed: u32,
        out: *mut u8,
        pos: u32,
        size: u32,
        last: i32,
    ) -> i32;
}

/// Split cabinets and external paths are unsupported. Each folder starts
/// with its own compression history and zero-based file offsets.
fn cabinet(b: &[u8]) -> Option<BTreeMap<&str, Vec<u8>>> {
    let folders = word(b, 26)?;
    let count = word(b, 28)?;
    // A signed cabinet reserves room in its header and has a tail.
    let signed = word(b, 30)? == 4;
    let table = if signed {
        if b.get(38..40)? != [0, 0] {
            return None;
        }
        40 + word(b, 36)?
    } else {
        36
    };
    let size = long(b, 8)?;
    if b.get(..4)? != b"MSCF"
        || !(size == b.len() || signed && size < b.len())
        || !(1..=MAX_ROWS).contains(&folders)
        || !(folders..=MAX_ROWS).contains(&count)
        || !(signed || word(b, 30)? == 0)
        || long(b, 16)? != table + folders * 8
    {
        return None;
    }
    let b = b.get(..size)?;
    let mut pos = long(b, table)?;
    let mut files = b.get(table + folders * 8..pos)?;
    let mut out = BTreeMap::new();
    let mut remaining = 64 * 1024 * 1024usize;
    let mut expanded = remaining;
    // The file table can reference earlier folders again. Sort by span so
    // we only retain one decompressed folder while resolving aliases.
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let n = long(files, 0)?;
        expanded = expanded.checked_sub(n)?;
        let start = long(files, 4)?;
        let folder = word(files, 8)?;
        files = files.get(16..)?;
        let end = files.iter().position(|&x| x == 0)?;
        let id = core::str::from_utf8(&files[..end]).ok()?;
        entries.push((folder, start, n, id));
        files = &files[end + 1..];
    }
    entries.sort_unstable();
    let mut entries = entries.into_iter().peekable();
    for folder in 0..folders {
        let start = table + folder * 8;
        if long(b, start)? != pos {
            return None;
        }
        let method = word(b, start + 6)?;
        let blocks = word(b, start + 4)?;
        let mut payload = Vec::new();
        #[cfg(wxe_native_lzx)]
        let mut scratch = [0u32; 1024];
        for frame in 0..blocks {
            let sum = long(b, pos)? as u32;
            let n = word(b, pos + 4)?;
            let size = word(b, pos + 6)?;
            if !(1..=32768).contains(&size) || (frame + 1 < blocks && size != 32768) {
                return None;
            }
            remaining = remaining.checked_sub(size)?;
            let block = b.get(pos + 8..pos + 8 + n)?;
            if sum != 0 && checksum(&b[pos + 4..pos + 8 + n]) != sum {
                return None;
            }
            match method {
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
                #[cfg(wxe_native_lzx)]
                m if m & 255 == 3 => {
                    let at = payload.len();
                    payload.resize(at + size, 0);
                    // SAFETY: scratch meets the decoder's static size/alignment checks.
                    // Both input and output are bounded above, and all prior bytes
                    // in this folder remain available for LZX distance references.
                    if unsafe {
                        wxe_msi_lzx_frame(
                            scratch.as_mut_ptr(),
                            (m >> 8) as u32,
                            block.as_ptr(),
                            n as u32,
                            payload.as_mut_ptr(),
                            at as u32,
                            size as u32,
                            (frame + 1 == blocks) as i32,
                        )
                    } == 0
                    {
                        return None;
                    }
                }
                _ => return None,
            }
            pos += 8 + n;
        }
        let mut offset = 0;
        let mut previous = None;
        while entries.peek().is_some_and(|entry| entry.0 == folder) {
            let (_, start, n, id) = entries.next()?;
            // Only exact aliases may overlap. All files consume output budget.
            if start != offset && previous != Some((start, n)) {
                return None;
            }
            previous = Some((start, n));
            offset = start.checked_add(n)?;
            if id.is_empty()
                || out
                    .insert(id, payload.get(start..offset)?.to_vec())
                    .is_some()
            {
                return None;
            }
        }
        if offset != payload.len() {
            return None;
        }
    }
    (files.is_empty() && pos == b.len() && out.len() == count).then_some(out)
}

// MsiFileHash is keyed by File_ and may omit versioned files.
fn file_hashes<'a>(
    db: &Streams,
    pool: &[&'a str],
    rows: usize,
) -> Option<BTreeMap<&'a str, [u8; 16]>> {
    let mut hashes = BTreeMap::new();
    if let Some(h) = db.get("!MsiFileHash") {
        let n = h.len() / 20;
        if n > rows || n * 20 != h.len() {
            return None;
        }
        for i in 0..n {
            let id = *pool.get(word(h, 2 * i)?)?;
            if id.is_empty() || word(h, 2 * (n + i))? != 0x8000 {
                return None;
            }
            let mut md5 = [0; 16];
            for j in 0..4 {
                let v = long(h, (4 + j * 4) * n + 4 * i)? as u32 ^ 0x80000000;
                md5[j * 4..j * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            if hashes.insert(id, md5).is_some() {
                return None;
            }
        }
    }
    Some(hashes)
}

// Legacy MSI generators record four zero DWORDs for a zero-byte file.
// The File table and the decoded cabinet must independently agree on size.
fn matches_file_hash(size: usize, actual: [u8; 16], expected: [u8; 16]) -> bool {
    actual == expected || (size == 0 && expected == [0; 16])
}

/// Validate an embedded cabinet independently of action support. Every
/// File entry must match exactly one payload, including any MSI file hash.
pub fn verify_payload(input: &[u8]) -> Option<(usize, usize, usize)> {
    let db = compound::decode(input)?;
    let pool = strings(&db)?;
    let text = |b: &[u8], i: usize| pool.get(word(b, i)?).copied();
    let media = db.get("!Media")?;
    if !matches!(media.len(), 12 | 14) || word(media, 0)? != 0x8001 {
        return None;
    }
    let name = text(media, media.len() - 6)?.strip_prefix('#')?;
    let mut files = cabinet(db.get(name)?)?;
    let rows = files.len();
    let t = db.get("!File")?;
    if rows == 0 || ![18 * rows, 20 * rows].contains(&t.len()) {
        return None;
    }
    let mut hashes = file_hashes(&db, &pool, rows)?;
    let checked = hashes.len();
    let mut size = 0;
    for i in 0..rows {
        let id = text(t, 2 * i)?;
        let bytes = files.remove(id)?;
        if long(t, 6 * rows + 4 * i)? ^ 0x80000000 != bytes.len() {
            return None;
        }
        if word(t, 14 * rows + 2 * i)? & pe_checksum::CHECKSUM != 0 {
            bytes.verify_image()?;
        }
        if let Some(hash) = hashes.remove(id) {
            if !matches_file_hash(bytes.len(), anyos_std::crypto::md5(&bytes), hash) {
                return None;
            }
        }
        size += bytes.len();
    }
    hashes.is_empty().then_some((rows, size, checked))
}

/// Most rows that a table or a cabinet may have. Row numbers of a table with
/// two-byte references cannot go beyond 65535 anyway.
const MAX_ROWS: usize = 32768;

fn safe(name: &str) -> bool {
    name.len() <= 54 && safe_leaf(name)
}

fn safe_leaf(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 220
        && !name.starts_with(' ')
        && !name.ends_with(['.', ' '])
        // The receipt of an installation lies among the files.
        && !name.get(..4).is_some_and(|s| s.eq_ignore_ascii_case(".wxe"))
        && name
            .bytes()
            .all(|c| (32..127).contains(&c) && !b"<>:\"/\\|?*[]".contains(&c))
        && !matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

// FileName uses short|long. DefaultDir can additionally specify a
// separate source after a colon. Embedded cabinets are keyed by file ID,
// so neither the source path nor the short alias becomes a disk path.
fn target_name(name: &str, directory: bool) -> Option<&str> {
    fn leaf(field: &str) -> Option<&str> {
        let target = match field.split_once('|') {
            Some((alias, long)) => {
                if alias.len() > 12 || !safe(&alias.replace('~', "_")) {
                    return None;
                }
                long
            }
            None => field,
        };
        safe_leaf(target).then_some(target)
    }
    let field = if directory {
        match name.split_once(':') {
            Some((target, source)) => {
                if source != "." {
                    // A source-only field often repeats the DOS alias.
                    leaf(&source.replace('~', "_"))?;
                }
                target
            }
            None => name,
        }
    } else {
        name
    };
    leaf(field)
}

fn strings(db: &Streams) -> Option<Vec<&str>> {
    let pool = db.get("!_StringPool")?;
    let mut data = db.get("!_StringData")?.as_slice();
    if word(pool, 2)? != 0 || pool.len() % 4 != 0 || pool.len() > 65536 * 4 {
        return None;
    }
    let mut out = alloc::vec![""];
    let mut entries = pool[4..].chunks_exact(4);
    while let Some(entry) = entries.next() {
        let mut n = word(entry, 0)?;
        // A text of 64 KiB and more has its length in a second entry.
        if n == 0 && word(entry, 2)? != 0 {
            n = long(entries.next()?, 0)?;
        }
        out.push(core::str::from_utf8(data.get(..n)?).ok()?);
        data = &data[n..];
    }
    data.is_empty().then_some(out)
}

/// A target of "." stands for the parent. A source name may follow.
fn same_folder(name: &str) -> bool {
    name.split(':').next() == Some(".")
}

/// Resolve under the guest C: drive, never relative to an arbitrary MSI
/// property. Standard folders come only from the virtual shell namespace.
fn drive_dir(
    tree: &BTreeMap<&str, (&str, &str)>,
    aliases: &folders::Aliases,
    overrides: &folders::Overrides,
    dir: &str,
) -> Option<String> {
    let mut parts = Vec::new();
    let mut current = dir;
    for _ in 0..32 {
        // A folder action runs after the command line has been applied.
        if let Some(path) = overrides.get(current).filter(|_| !aliases.contains_key(current)) {
            tree.get(current)?;
            if !path.is_empty() {
                parts.extend(path.rsplit('/'));
            }
            parts.reverse();
            return Some(parts.join("/"));
        }
        if current == "TARGETDIR" {
            parts.reverse();
            return Some(parts.join("/"));
        }
        let &(parent, name) = tree.get(current)?;
        if let Some(folder) = folders::resolve(aliases.get(current).copied().unwrap_or(current)) {
            let prefix = folder.strip_prefix(r"C:\")?.trim_end_matches('\\');
            if !prefix.is_empty() {
                parts.extend(prefix.rsplit('\\'));
            }
            parts.reverse();
            return Some(parts.join("/"));
        }
        if !same_folder(name) { parts.push(target_name(name, true)?); }
        current = parent;
    }
    None
}

/// Resolve a Directory row under the same application root as every file.
/// A dot aliases its parent, never a path supplied by the caller.
fn relative_dir<'a>(
    tree: &BTreeMap<&'a str, (&'a str, &'a str)>,
    mut dir: &'a str,
    root: &mut Option<&'a str>,
    aliases: &folders::Aliases,
) -> Option<String> {
    let mut parts = Vec::new();
    for _ in 0..16 {
        if let Some(alias) = aliases.get(dir) {
            // A package can alias a known root, never redefine it with a
            // literal path. Unsupported roots fail before the transaction.
            if *alias != "ProgramFilesFolder" { return None; }
            dir = "ProgramFilesFolder";
        }
        if dir == "ProgramFilesFolder" { break; }
        let &(parent, name) = tree.get(dir)?;
        if !same_folder(name) {
            parts.push(target_name(name, true)?);
        }
        dir = parent;
    }
    if dir != "ProgramFilesFolder" { return None; }
    // The product is found again by listing the application roots.
    let base = parts.pop().filter(|name| safe(name))?;
    if *root.get_or_insert(base) != base { return None; }
    parts.reverse();
    Some(parts.join("/"))
}

fn string_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(core::iter::once(0)).flat_map(u16::to_le_bytes).collect()
}

// Component attributes that affect key paths and registry view.
const REG_KEY: usize = 4;
const SHARED_DLL: usize = 8;
const TRANSITIVE: usize = 64;
/// An existing key file is kept. The transaction replaces only older versions
/// of a file, see versioning.rs, so this makes no difference for others.
const NEVER_OVERWRITE: usize = 128;
const WIN64: usize = 256;
/// Registry reflection, components of superseded patches and components shared
/// among patches: without an effect on a product that has no patches.
const PATCHES_ONLY: usize = 512 | 1024 | 2048;
type ComponentPaths<'a> = BTreeMap<&'a str, (String, &'a str, bool, usize)>;

/// Resolve each component into a single new application tree.
/// The MSI Directory identifiers are references, never filesystem names.
fn targets<'a>(
    db: &Streams,
    pool: &[&'a str],
    selected: &BTreeMap<&str, bool>,
    components: &[(&str, Option<bool>)],
    aliases: &folders::Aliases,
    overrides: &folders::Overrides,
    multi_root: bool,
) -> Option<(String, ComponentPaths<'a>, Vec<String>)> {
    let text = |b: &[u8], i: usize| pool.get(word(b, i)?).copied();
    let feature = db.get("!Feature")?;
    let links = db.get("!FeatureComponents")?;
    let comp = db.get("!Component")?;
    let count = comp.len() / 12;
    let features = selected.len();
    let pairs = links.len() / 4;
    if !(1..=MAX_ROWS).contains(&count)
        || comp.len() != count * 12
        || !(1..=4096).contains(&features)
        || feature.len() != 16 * features
        || !(count..=65535).contains(&pairs)
        || links.len() != pairs * 4
    {
        return None;
    }
    for i in 0..features {
        // DisallowAdvertise and UIDisallowAbsent constrain advertising
        // and UI choices only. This engine performs local transactions.
        const LOCAL_FLAGS: usize = 0x04 | 0x08 | 0x10;
        if (word(feature, 2 * (7 * features + i))? ^ 0x8000) & !LOCAL_FLAGS != 0 {
            return None;
        }
    }
    let mut members = BTreeMap::new();
    let mut seen = alloc::collections::BTreeSet::new();
    for row in 0..pairs {
        let feature = text(links, 2 * row)?;
        let component = text(links, 2 * (pairs + row))?;
        if !seen.insert((feature, component)) {
            return None;
        }
        *members.entry(component).or_insert(false) |= *selected.get(feature)?;
    }
    let dirs = db.get("!Directory")?;
    let rows = dirs.len() / 6;
    if rows > 4096 || rows * 6 != dirs.len() {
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
        || (!multi_root && tree.get("ProgramFilesFolder") != Some(&("TARGETDIR", ".")))
    {
        return None;
    }
    let mut root = None;
    let resolve = |dir: &'a str, root: &mut Option<&'a str>| {
        if multi_root { drive_dir(&tree, aliases, overrides, dir) }
        else { relative_dir(&tree, dir, root, aliases) }
    };
    let mut paths = BTreeMap::new();
    for r in 0..count {
        let id = text(comp, 2 * r)?;
        let (costed_id, enabled) = *components.get(r)?;
        let active = members.remove(id)? && enabled?;
        let flags = word(comp, 2 * (3 * count + r))? ^ 0x8000;
        // Reinstall is not supported. Transitive conditions are evaluated
        // during fresh costing and verified again on receipt replay.
        if id != costed_id
            || id.is_empty()
            || (active && flags & !(REG_KEY | SHARED_DLL | TRANSITIVE | NEVER_OVERWRITE | WIN64 | PATCHES_ONLY) != 0)
        {
            return None;
        }
        let key = text(comp, 2 * (5 * count + r))?;
        if flags & REG_KEY != 0 && (key.is_empty() || flags & SHARED_DLL != 0)
        {
            return None;
        }
        let dir = text(comp, 2 * (2 * count + r))?;
        paths.insert(id, (resolve(dir, &mut root)?, key, active, flags));
    }
    if !members.is_empty() {
        return None;
    }
    let mut folders = alloc::collections::BTreeSet::new();
    if let Some(table) = db.get("!CreateFolder") {
        let n = table.len() / 4;
        if n > 16384 || table.len() != 4 * n { return None; }
        let mut keys = alloc::collections::BTreeSet::new();
        for r in 0..n {
            let dir = text(table, 2 * r)?;
            let component = text(table, 2 * (n + r))?;
            if !keys.insert((dir, component)) { return None; }
            let (_, _, active, _) = paths.get(component)?;
            let path = resolve(dir, &mut root)?;
            if *active && !path.is_empty() { folders.insert(path); }
        }
    }
    Some((if multi_root { String::new() } else { root?.into() }, paths, folders.into_iter().collect()))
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

// Keep one execute-sequence planner for memory-backed cabinets and private
// scratch streams. Architecture selection reads only the two PE headers.
trait Content: Clone {
    fn len(&self) -> usize;
    fn read_at(&self, at: usize, out: &mut [u8]) -> Option<()>;
    fn digest(&self) -> Option<[u8; 16]>;

    fn verify_image(&self) -> Option<()> {
        pe_checksum::verify(self)
    }

    /// All bytes. "path" is the place on the drive of a file without a source
    /// of its own, which is the case for an installed product.
    fn whole(&self, _path: &str) -> Option<Vec<u8>> {
        let mut data = alloc::vec![0; self.len()];
        self.read_at(0, &mut data)?;
        Some(data)
    }

    fn machine(&self) -> Option<usize> {
        let mut dos = [0; 64];
        self.read_at(0, &mut dos)?;
        let mut header = [0; 26];
        self.read_at(long(&dos, 0x3c)?, &mut header)?;
        if !dos.starts_with(b"MZ") || !header.starts_with(b"PE\0\0")
            || word(&header, 24)? != 0x20b || word(&header, 22)? & 2 == 0 {
            return None;
        }
        word(&header, 4)
    }
}

impl Content for Vec<u8> {
    fn len(&self) -> usize { Vec::len(self) }

    fn read_at(&self, at: usize, out: &mut [u8]) -> Option<()> {
        out.copy_from_slice(self.get(at..)?.get(..out.len())?);
        Some(())
    }

    fn digest(&self) -> Option<[u8; 16]> { Some(anyos_std::crypto::md5(self)) }
}

// Some packages ship both Itanium and AMD64 builds at the same target.
// Resolve only this exact pair, after checking both original payloads.
fn select_architecture<T: Content>(files: &mut Vec<(String, T)>, versions: &[&str]) -> Option<()> {
    let mut seen = BTreeMap::new();
    let mut discard = Vec::new();
    for (i, (name, data)) in files.iter().enumerate() {
        let entry = seen.entry(name.to_ascii_lowercase()).or_insert(Some(i));
        let j = (*entry)?;
        if i == j { continue; }
        let version = *versions.get(i)?;
        if version.is_empty() || version != *versions.get(j)? || name != &files[j].0 {
            return None;
        }
        discard.push(match (files[j].1.machine()?, data.machine()?) {
            (0x0200, 0x8664) => j,
            (0x8664, 0x0200) => i,
            _ => return None,
        });
        *entry = None;
    }
    discard.sort_unstable();
    for i in discard.into_iter().rev() { files.remove(i); }
    Some(())
}

fn plan(db: &Streams, options: &options::Options) -> Option<Package> {
    plan_with(db, options, |media| {
        let mut files = BTreeMap::new();
        for medium in media {
            for (id, data) in cabinet(db.get(medium.cabinet.strip_prefix('#')?)?)? {
                files.insert(id.into(), data).is_none().then_some(())?;
            }
        }
        Some(files)
    })
}

fn plan_with<T: Content>(
    db: &Streams,
    options: &options::Options,
    source: impl FnOnce(&[media::Medium]) -> Option<BTreeMap<String, T>>,
) -> Option<Package<T>> {
    for (key, value) in db {
        if !value.is_empty()
            && key.starts_with('!')
            && !(native_image::table(key) && options.empty_native_schedule)
            && !(options.immediate && installshield::table(key))
            && !(key == "!SelfReg" && options.registry && options.deferred)
            && !(key == "!Upgrade" && options.unrelated)
            && !(key == "!Binary" && (options.immediate || options.deferred))
            && !(options.deferred && tables::custom(key) && !native_image::table(key))
            && !matches!(
                key.as_str(),
                "!_Columns"
                    | "!_Tables"
                    | "!_StringData"
                    | "!_StringPool"
                    | "!Property" | "!Shortcut" | "!RemoveFile"
                    | "!Icon" | "!ModuleComponents" | "!ModuleSignature"
                    | "!ModuleInstallExecuteSequence" | "!ModuleInstallUISequence"
                    | "!Directory" | "!DuplicateFile"
                    // Presentation tables do not participate in the execute sequence.
                    | "!ActionText" | "!Control" | "!ControlCondition" | "!ControlEvent"
                    | "!CheckBox" | "!ComboBox" | "!ListBox" | "!ListView" | "!Billboard"
                    // Notes of the authoring tool without an effect at run time.
                    | "!ISCustomActionReference" | "!ISDFLInfo" | "!FileSaid"
                    | "!InitializationSequence" | "!SxsMsmGenComponents"
                    // Texts for the setup program and the signers of later patches.
                    | "!FeatureExtensionData" | "!MsiPatchCertificate"
                    // Hints for the taskbar of Windows. The shortcut works without them.
                    | "!MsiShortcutProperty"
                    // Dependencies of merged modules and hints for file protection.
                    | "!ModuleDependency" | "!MsiSFCBypass"
                    // Read by the dependency check of a removal only.
                    | "!WixDependencyProvider" | "!Wix4DependencyProvider"
                    // Costing evaluates these rows.
                    | "!LaunchCondition"
                    | "!Dialog" | "!EventMapping" | "!RadioButton" | "!TextStyle" | "!UIText"
                    | "!CreateFolder"
                    | "!ServiceInstall"
                    | "!ServiceControl" | "!MsiServiceConfig" | "!Font"
                    | "!Wix4SecureObject"
                    | "!LockPermissions"
                    | "!CustomAction"
                    | "!Registry"
                    | "!Environment"
                    | "!Class"
                    | "!ProgId"
                    | "!AppId"
                    | "!TypeLib"
                    | "!_Validation"
                    | "!Error"
                    | "!RegLocator"
                    | "!DrLocator"
                    | "!CompLocator"
                    | "!Signature"
                    | "!AppSearch"
                    | "!File"
                    | "!Component"
                    | "!Condition"
                    | "!Feature"
                    | "!FeatureComponents"
                    | "!MsiFileHash"
                    // The worker has the caller check the cabinets.
                    | "!MsiDigitalCertificate" | "!MsiDigitalSignature"
                    | "!MsiAssembly"
                    | "!MsiAssemblyName"
                    | "!Media"
                    | "!AdminExecuteSequence"
                    | "!AdminUISequence"
                    | "!InstallUISequence"
                    | "!AdvtExecuteSequence"
                    | "!InstallExecuteSequence"
            )
        {
            #[cfg(feature = "msi-snapshot-trace")]
            tables::trace_rejection(key, value.len());
            return None;
        }
    }
    let pool = strings(db)?;
    metadata::validate(db, &pool)?;
    installshield::validate(db, &pool)?;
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
    // The name is only shown, never part of a path.
    if name.is_empty() || name.len() > 255 || name.chars().any(char::is_control) || !product_code(code) {
        return None;
    }
    let preview = sequence::cost(db, options, true)?;
    let mut install = false;
    // Without File rows there is no step that has to come first.
    let fileless = db.get("!File").is_none_or(|t| t.is_empty());
    let mut duplicate_files = false;
    let mut install_services = false;
    let (mut configure_services, mut register_fonts) = (false, false);
    let mut finalized = false;
    let mut create_folders = false;
    let mut remove_folders = false;
    let mut publish = false;
    let mut unpublish = false;
    let (mut create_shortcuts, mut remove_files) = (false, false);
    let (mut publish_assembly, mut unpublish_assembly) = (false, false);
    let (mut register_class, mut unregister_class) = (false, false);
    let (mut register_progid, mut unregister_progid) = (false, false);
    let (mut register_types, mut unregister_types) = (false, false);
    let (mut write_environment, mut remove_environment) = (false, false);
    let steps = sequence::transaction_steps(db, &pool, &preview.assignments, &preview.inactive_deferred)?;
    let modules = selfreg::rows(db, &pool, &steps)?;
    let mut module_paths = BTreeMap::new();
    let mut protected = Vec::new();
    for step in steps {
        if step.order < 0 && options.immediate && preview.handled_actions.contains(&step.name) {
            // Terminal Type 1 callbacks are dispatched once by the live PE host.
            continue;
        }
        if options.empty_native_schedule && native_image::action(step.name) {
            continue;
        }
        let custom_action = preview.handled_actions.contains(&step.name);
        // A live session has returned its final script-generation properties.
        // Never discard an actual reboot request or a conditional expression.
        if !custom_action && options.cost_action.is_some() && install
            && step.name == "ScheduleReboot" && step.condition == "ISSCHEDULEREBOOT"
            && prop("ISSCHEDULEREBOOT").is_none() && options.get("ISSCHEDULEREBOOT").is_none() {
            continue;
        }
        // The live cost prefix has already checked these discovery rows.
        // Preflight rejects nonempty upgrade, CCP and isolation tables.
        if options.cost_action.is_some() && !finalized && !custom_action && matches!(step.name,
            "LaunchConditions" | "FindRelatedProducts" | "CCPSearch" | "RMCCPSearch" | "IsolateComponents") {
            continue;
        }
        // Without rows there is no earlier product to look for.
        if matches!(step.name, "CCPSearch" | "RMCCPSearch")
            && !custom_action
            && !finalized
            && db.get("!CCPSearch").is_none_or(|t| t.is_empty())
        {
            continue;
        }
        // Removal keeps its own rollback data and never honours this switch.
        if matches!(step.name, "DisableRollback" | "CCPSearch" | "RMCCPSearch")
            && !custom_action
            && step.order > 0
            && sequence::inactive(&step, options)
        {
            continue;
        }
        // The preflight table allowlist excludes
        // all other unsupported data tables. Costing verifies InstallFiles
        // and ResolveSource conditions. The private assembly index follows
        // package ownership even when there is no Fusion unpublish job.
        let checked = matches!(step.name, "SelfUnregModules" | "InstallFiles" | "ResolveSource")
            || (matches!(step.name, "StopServices" | "DeleteServices" | "InstallServices" | "StartServices"
                    | "MsiConfigureServices")
                && sequence::version_only(step.condition)
                && sequence::fresh_condition(db, &pool, step.condition) == Some(true))
            || (matches!(step.name, "AllocateRegistrySpace" | "InstallExecute")
                && step.condition.eq_ignore_ascii_case("Not Installed"))
            || (step.name == "MsiUnpublishAssemblies" && step.condition == "MsiNetAssemblySupport");
        if (!custom_action && !checked && !step.condition.is_empty()) || step.order <= 0 {
            return None;
        }
        let after = install || (fileless && finalized);
        match step.name {
            "InstallFiles" => {
                if !finalized {
                    return None;
                }
                install = true;
            }
            "CostFinalize" => finalized = true,
            "AppSearch" if !finalized => {}
            "RemoveFolders" if finalized => remove_folders = true,
            "CreateFolders" if finalized && !install => create_folders = true,
            "CreateShortcuts" if after => create_shortcuts = true,
            "RemoveFiles" if finalized => remove_files = true,
            "RemoveRegistryValues" if !publish => unpublish = true,
            "DuplicateFiles" if after && !duplicate_files => duplicate_files = true,
            "InstallServices" if after && !install_services => install_services = true,
            "MsiConfigureServices" if install_services => configure_services = true,
            "RegisterFonts" if after => register_fonts = true,
            "WriteRegistryValues" if after => publish = true,
            "MsiPublishAssemblies" if after => publish_assembly = true,
            "MsiUnpublishAssemblies" if !install => unpublish_assembly = true,
            "RegisterClassInfo" if after => register_class = true,
            "UnregisterClassInfo" if !install => unregister_class = true,
            "RegisterProgIdInfo" if after => register_progid = true,
            "UnregisterProgIdInfo" if !install => unregister_progid = true,
            // Costing has evaluated the LaunchCondition table. The caller has
            // looked for the products of an Upgrade table.
            "FindRelatedProducts" | "LaunchConditions" if !finalized => {}
            "FindRelatedProducts" if !install => {}
            "CostInitialize" | "FileCost" | "ValidateProductID" | "InstallValidate"
            | "InstallInitialize" | "ProcessComponents" | "UnpublishFeatures"
            | "RegisterUser" | "RegisterProduct" | "PublishFeatures" | "PublishProduct"
            | "InstallFinalize" => {}
            // The source is already opened and validated. Only one
            // transaction boundary is supported, after file installation.
            "ResolveSource" if !finalized => {}
            // The table allowlist excludes rows of the IsolatedComponent table.
            "IsolateComponents" if !finalized => {}
            "InstallExecute" if after => {}
            // No actionable rows remain after resource costing and the table
            // allowlist above.
            "MigrateFeatureStates" if finalized && !install => {}
            // Behind the files, too, once no related product is left to remove.
            "RemoveExistingProducts" if finalized && (!install || options.unrelated) => {}
            "UnregisterTypeLibraries" if finalized && !install => unregister_types = true,
            "RegisterTypeLibraries" if after => register_types = true,
            "RemoveEnvironmentStrings" if finalized && !install => remove_environment = true,
            "WriteEnvironmentStrings" if after => write_environment = true,
            "UnregisterComPlus" if finalized && !install => {}
            "PatchFiles" | "RegisterComPlus" if after => {}
            "SetODBCFolders" | "CreateShortcuts" | "RegisterExtensionInfo" | "RegisterMIMEInfo"
            | "PublishComponents" | "AllocateRegistrySpace" | "RemoveODBC"
            | "UnpublishComponents" | "StopServices" | "DeleteServices" | "SelfUnregModules"
            | "UnregisterFonts" | "UnregisterExtensionInfo" | "UnregisterMIMEInfo" | "RemoveIniValues"
            | "RemoveShortcuts" | "RemoveDuplicateFiles" | "MoveFiles"
            | "WriteIniValues" | "WriteEnvironmentStrings"
            | "StartServices" | "BindImage" | "SelfRegModules" | "InstallODBC" => {}
            _ if custom_action => continue,
            _ => return None,
        }
        if custom_action {
            // A custom action cannot shadow a standard action.
            return None;
        }
    }
    if !install && !(fileless && finalized) {
        return None;
    }
    let selection = preview
        .features
        .into_iter()
        .map(|(id, active)| Some((id, active?)))
        .collect::<Option<BTreeMap<_, _>>>()?;
    // Removal has only the receipt's feature list. Never install a
    // component set that cannot be reproduced from that list.
    if !options.values.is_empty() || selection.len() > 1 {
        let mut replay = options::Options::default();
        replay.search = options.search.clone();
        replay.immediate = options.immediate;
        replay.cost_action = options.cost_action.clone();
        replay.late_location = options.late_location.clone();
        replay.script_actions = options.script_actions.clone();
        replay.scheduled = options.scheduled.clone();
        replay.rows = options.rows.clone();
        replay.registry = options.registry;
        replay.deferred = options.deferred;
        replay.replay = true;
        replay.empty_native_schedule = options.empty_native_schedule;
        replay.unrelated = options.unrelated;
        replay.source = options.source.clone();
        if selection.len() > 1 {
            let ids = selection
                .iter()
                .filter_map(|(&k, &v)| v.then_some(k))
                .collect::<Vec<_>>();
            replay.values.insert("ADDLOCAL".into(), ids.join(","));
        }
        if !preview.advertised.is_empty() {
            replay
                .values
                .insert("ADVERTISE".into(), preview.advertised.join(","));
        }
        if let Some(scope) = options.get("ALLUSERS") {
            replay.values.insert("ALLUSERS".into(), scope.into());
        }
        for (id, path) in &preview.overrides {
            replay.values.insert((*id).into(), alloc::format!("C:\\{}", path.replace('/', "\\")));
        }
        let replayed = sequence::cost(db, &replay, true)?;
        if !sequence::same_inactive(&preview.inactive_deferred, &replayed.inactive_deferred) || replayed.aliases != preview.aliases
            || replayed.overrides != preview.overrides
            || replayed.components != preview.components
            || replayed.advertised != preview.advertised
            || replayed
                .features
                .iter()
                .any(|(id, active)| selection.get(id) != active.as_ref())
        {
            return None;
        }
    }
    if db.get("!CreateFolder").is_some_and(|t| !t.is_empty()) && !(remove_folders && create_folders) {
        return None;
    }
    // A selected destination is independent of the single application root.
    let filled = |name: &str| db.get(name).is_some_and(|t| !t.is_empty());
    let media = media::table(db, &pool)?;
    signature::cabinets(db, &pool)?;
    let shortcuts = filled("!Shortcut");
    if (shortcuts && !create_shortcuts) || (filled("!RemoveFile") && !remove_files) {
        return None;
    }
    let mut stores = BTreeMap::new();
    if filled("!MsiAssembly") {
        stores = assembly::stores(db, &pool)?;
    }
    let single = if stores.is_empty() && preview.overrides.is_empty() && !shortcuts && !media::external(&media) {
        targets(db, &pool, &selection, &preview.components, &preview.aliases, &preview.overrides, false)
    } else {
        None
    };
    let (directory, paths, folders, multi_root) = if let Some((directory, paths, folders)) = single {
        (directory, paths, folders, false)
    } else {
        if !options.registry { return None; }
        let (_, mut paths, folders) = targets(db, &pool, &selection, &preview.components, &preview.aliases, &preview.overrides, true)?;
        for (component, store) in stores {
            paths.get_mut(component)?.0 = store;
        }
        (alloc::format!("MSI-{}", &code[1..37]), paths, folders, true)
    };
    let registry_rows = db.get("!Registry").is_some_and(|t| !t.is_empty());
    if registry_rows && (!options.registry || !publish || !unpublish) {
        return None;
    }
    let classes = db.get("!Class").is_some_and(|t| !t.is_empty());
    let progids = db.get("!ProgId").is_some_and(|t| !t.is_empty());
    if (classes && !(options.registry && register_class && unregister_class))
        || (progids && !(options.registry && register_progid && unregister_progid))
    {
        return None;
    }
    let environment = db.get("!Environment").is_some_and(|t| !t.is_empty());
    if environment && !(options.registry && write_environment && remove_environment) {
        return None;
    }
    let assemblies = ["!MsiAssembly", "!MsiAssemblyName"]
        .iter().any(|k| db.get(*k).is_some_and(|t| !t.is_empty()));
    if assemblies && !(options.registry && publish_assembly && unpublish_assembly) {
        return None;
    }
    let mut libraries = type_libraries::rows(db, &pool, &paths)?;
    if !libraries.is_empty() && !(options.registry && register_types && unregister_types) {
        return None;
    }
    let fonts = filled("!Font");
    if fonts && !(options.registry && register_fonts) {
        return None;
    }
    let mut owners = BTreeMap::new();
    let mut installed = BTreeMap::new();
    let mut missing = paths.clone();
    if let Some(table) = db.get("!Registry") {
        let n = table.len() / 12;
        if n > 16384 || n * 12 != table.len() {
            return None;
        }
        for r in 0..n {
            let id = text(table, 2 * r)?;
            let component = text(table, 2 * (5 * n + r))?;
            let (_, key, _, flags) = paths.get(component)?;
            if flags & REG_KEY != 0 && *key == id {
                missing.remove(component);
            }
        }
    }
    // A null KeyPath designates the component directory itself. Such a
    // component can consist of shortcuts, registry rows or nothing at all.
    missing.retain(|_, (_, key, _, _)| !key.is_empty());
    let mut data = source(&media)?;
    let table = db.get("!File").map_or(&[][..], |t| &t[..]);
    let sequences = media::sequences(db, &pool)?;
    let rows = sequences.len();
    if data.len() > rows || media.last().map_or(0, |m| m.last) < rows {
        return None;
    }
    let listed = (0..rows).map(|r| {
        Some((text(table, 2 * r)?, paths.get(text(table, 2 * rows + 2 * r)?)?.2))
    }).collect::<Option<Vec<_>>>()?;
    media::complete(&listed, &data)?;
    let mut hashes = file_hashes(db, &pool, rows)?;
    let require_hash = !hashes.is_empty();
    let mut seen = alloc::collections::BTreeSet::new();
    let mut files: Vec<(String, T)> = Vec::new();
    let mut versions = Vec::new();
    let mut versioned = Vec::new();
    for r in 0..rows {
        let sequence = sequences[r];
        if sequence == 0 || sequence > media.last()?.last || !seen.insert(sequence) {
            return None;
        }
        let id = text(table, 2 * r)?;
        let file = target_name(text(table, 4 * rows + 2 * r)?, false)?;
        let owner = text(table, 2 * rows + 2 * r)?;
        owners.insert(id, owner);
        let (subdir, key, active, flags) = paths.get(owner)?;
        if flags & REG_KEY == 0 && (key.is_empty() || *key == id) {
            missing.remove(owner);
        }
        let path = if subdir.is_empty() {
            String::from(file)
        } else {
            alloc::format!("{subdir}/{file}")
        };
        let attributes = word(table, 14 * rows + 2 * r)?;
        let attributes = if attributes == 0 { 0 } else { attributes ^ 0x8000 };
        // Media determines compression. Check flagged embedded files below.
        let other = attributes & !(0x6200 | pe_checksum::CHECKSUM);
        let readonly = other == 1 && options.registry && options.deferred;
        if path.len() > 220
            || (!readonly && other != 0)
        {
            return None;
        }
        let Some(bytes) = data.remove(id) else {
            hashes.remove(id); // of a part that stays out, see media::complete
            continue;
        };
        if long(table, 6 * rows + 4 * r)? ^ 0x80000000 != bytes.len() {
            return None;
        }
        if let Some(hash) = hashes.remove(id) {
            if !matches_file_hash(bytes.len(), bytes.digest()?, hash) {
                return None;
            }
        } else if *active && require_hash && text(table, 10 * rows + 2 * r)?.is_empty() {
            return None;
        }
        if *active {
            if attributes & pe_checksum::CHECKSUM != 0 {
                bytes.verify_image()?;
            }
            type_libraries::read(&mut libraries, id, &path, &bytes)?;
            if readonly || fonts || shortcuts || !libraries.is_empty() || !modules.is_empty() || registry_rows || classes || assemblies || install_services || flags & SHARED_DLL != 0 {
                let target = if multi_root {
                    alloc::format!(r"C:\{}", path.replace('/', "\\"))
                } else {
                    alloc::format!(
                        r"C:\Program Files (x86)\{}\{}",
                        directory,
                        path.replace('/', "\\")
                    )
                };
                if readonly {
                    if target.encode_utf16().count() > 255 {
                        return None;
                    }
                    protected.push((files.len(), target.clone()));
                }
                if modules.contains(&id) {
                    selfreg::validate(&target, &bytes)?;
                    module_paths.insert(id, (files.len(), target.clone()));
                }
                if installed.insert(id, target).is_some() {
                    return None;
                }
            }
            versions.push(text(table, 10 * rows + 2 * r)?);
            versioned.push((id, path.clone(), text(table, 10 * rows + 2 * r)?));
            files.push((path, bytes));
        }
    }
    if (files.is_empty() && rows != 0) || !missing.is_empty() || !hashes.is_empty() {
        return None;
    }
    duplicate::append(db, &pool, &paths, &preview.aliases, &preview.overrides,
        if multi_root { None } else { Some(directory.as_str()) },
        duplicate_files, &folders, rows, &mut files)?;
    let fonts = font::plan(db, &pool, &paths, &owners, &installed)?;
    let mut selfreg = Vec::new();
    for id in modules {
        if let Some((index, path)) = module_paths.remove(id) {
            // An architecture collision would make the selected DLL ambiguous.
            if files.iter().filter(|f| f.0.eq_ignore_ascii_case(&files[index].0)).count() != 1 {
                return None;
            }
            selfreg.push(path);
        } else if !(0..rows).any(|r| text(table, 2 * r) == Some(id)) {
            return None;
        }
    }
    let mut readonly = Vec::new();
    if !protected.is_empty() {
        let mut counts = BTreeMap::new();
        for (path, _) in &files {
            *counts.entry(path.to_ascii_lowercase()).or_insert(0usize) += 1;
        }
        for (index, path) in protected {
            if counts.get(&files[index].0.to_ascii_lowercase()) != Some(&1) {
                return None;
            }
            readonly.push(path);
        }
    }
    select_architecture(&mut files, &versions)?;
    let mut directories = BTreeMap::new();
    let mut component_dirs = BTreeMap::new();
    if registry_rows || shortcuts || !libraries.is_empty() {
        let table = db.get("!Directory")?;
        let n = table.len() / 6;
        let mut tree = BTreeMap::new();
        for row in 0..n {
            tree.insert(
                text(table, 2 * row)?,
                (text(table, 2 * (n + row))?, text(table, 2 * (2 * n + row))?),
            );
        }
        for &id in tree.keys() {
            if let Some(path) = drive_dir(&tree, &preview.aliases, &preview.overrides, id) {
                let mut value = alloc::format!("C:\\{}", path.replace('/', "\\"));
                if !value.ends_with('\\') {
                    value.push('\\');
                }
                directories.insert(id, value);
            }
        }
        for (&id, (path, _, active, _)) in &paths {
            if *active {
                let full = if multi_root {
                    path.clone()
                } else {
                    alloc::format!("Program Files (x86)/{directory}/{path}")
                };
                component_dirs.insert(
                    id,
                    alloc::format!("C:\\{}", full.trim_end_matches('/').replace('/', "\\")),
                );
            }
        }
    }
    let scope = options.get("ALLUSERS");
    let all_users = match scope.or(prop("ALLUSERS")) {
        Some("") => None,
        Some("2") => {
            // Receipt replay cannot recover a caller-supplied change of scope.
            let user = prop("MSIINSTALLPERUSER") == Some("1");
            if options.get("MSIINSTALLPERUSER").is_some_and(|v| (v == "1") != user) {
                return None;
            }
            (sequence::privileged() && !user).then_some("1")
        }
        value => value,
    };
    let mut versions = versioning::rules(&versioned);
    let generated = if shortcuts {
        let taken = files.iter().map(|(path, _)| path.to_ascii_lowercase()).collect();
        shortcut::plan(db, &pool, code, &paths, &installed, &directories, &component_dirs, taken,
            &folders::icons(all_users.is_some()), &mut versions)?
    } else {
        Vec::new()
    };
    // Registry rows may also name properties of the package.
    let mut names = directories.clone();
    for (key, value) in properties::fixed(db, &pool, options)? {
        names.entry(key).or_insert(value);
    }
    let mut origin = None;
    if properties::reads_source(db, &pool)? {
        origin = Some(options.source.clone()?);
        names.entry("SourceDir").or_insert(options.source.clone()?);
    }
    for key in properties::undefined(db, &pool, options)? {
        names.entry(key).or_default();
    }
    // A reference to a file that the package does not have is empty, too.
    let mut named_files = installed.clone();
    for id in properties::missing_files(db, &pool)? {
        named_files.entry(id).or_default();
    }
    let mut registry = registry::plan(
        db,
        &pool,
        &options.rows,
        all_users,
        &paths,
        &names,
        &component_dirs,
        &named_files,
        &selection,
    )?;
    environment::plan(db, &pool, &paths, &names, &component_dirs, &named_files, &mut registry)?;
    type_libraries::publish(&libraries, all_users, &paths, &directories, &installed, &selection, &mut registry)?;
    registry.extend(resources::services(db, &pool, &paths, &installed,
        install_services && options.registry && all_users == Some("1") && sequence::privileged(),
        configure_services)?);
    let mut shared = BTreeMap::new();
    for (_, key, active, flags) in paths.values() {
        if *active && !key.is_empty() && flags & SHARED_DLL != 0 {
            if !options.registry {
                return None;
            }
            let root = if flags & WIN64 != 0 { 18 } else { 2 };
            *shared.entry((root, installed.get(key)?.clone())).or_insert(0u32) += 1;
        }
    }
    for ((root, name), owners) in shared {
        registry.push(registry::Value {
            root, key: r"Software\Microsoft\Windows\CurrentVersion\SharedDLLs".into(),
            name, kind: 4, data: owners.to_le_bytes().to_vec(),
        });
    }
    if assemblies {
        assembly::publish(db, &pool, all_users, &paths, &selection, &installed, &mut registry)?;
    }
    Some(Package {
        multi_root,
        selfreg,
        readonly,
        fonts,
        services: resources::stopped(db, &pool, &paths)?,
        script: preview.script,
        registry,
        name: name.into(),
        code: code.into(),
        advertised: preview.advertised.into_iter().map(String::from).collect(),
        overrides: preview
            .overrides
            .into_iter()
            .map(|(id, path)| (id.into(), path))
            .collect(),
        source: origin,
        scope: scope.map(String::from),
        rows: options.rows.clone(),
        features: selection
            .into_iter()
            .map(|(id, active)| (id.into(), active))
            .collect(),
        directory,
        folders,
        files,
        versions,
        generated,
    })
}

pub fn parse(input: &[u8]) -> Option<Package> {
    plan(&compound::decode(input)?, &options::Options::default())
}

#[cfg(test)]
mod cabinet_tests {
    use super::{cabinet, file_hashes, target_name, Streams};

    #[test]
    #[cfg(wxe_native_lzx)]
    #[ignore = "WXE_ISSCRIPT_MSI must point to the original trial ISScript11.Msi"]
    fn installscript_engine_plan() {
        let input = std::fs::read(std::env::var("WXE_ISSCRIPT_MSI").unwrap()).unwrap();
        assert_eq!(super::verify_payload(&input), Some((12, 2701271, 2)));
        let db = super::compound::decode(&input).unwrap();
        let mut options = super::options::Options::default();
        options.registry = true;
        options.deferred = true;
        let package = super::plan(&db, &options).unwrap();
        assert_eq!(package.files.len(), 12);
        let file = |suffix: &str| &package.files.iter()
            .find(|(path, _)| path.ends_with(suffix)).unwrap().1;
        assert_eq!(file("/IDriver.exe"), file("/IDriver2.exe"));
        let path = crate::typelib::registered_path(
            "{6AB6BBD4-8C50-4F3D-9724-314F3D2478E9}",
            |key, name| {
                let key = alloc::format!(r"Software\Classes\{key}");
                let value = package.registry.iter().find(|v| {
                    v.key.eq_ignore_ascii_case(&key) && v.name == name && v.kind == 1
                })?;
                let units: alloc::vec::Vec<_> = value.data.chunks_exact(2)
                    .map(|w| u16::from_le_bytes([w[0], w[1]])).collect();
                alloc::string::String::from_utf16(units.strip_suffix(&[0])?).ok()
            },
        ).unwrap();
        let server = path.strip_prefix("C:\\").unwrap().replace('\\', "/");
        let bytes = crate::typelib::resource(file(&server)).unwrap();
        assert!(bytes.starts_with(b"SLTG"));
        let iid = [0xd4, 0xbb, 0xb6, 0x6a, 0x50, 0x8c, 0x3d, 0x4f,
                   0x97, 0x24, 0x31, 0x4f, 0x3d, 0x24, 0x78, 0xe9];
        let ty = crate::sltg::lookup(bytes, &iid).unwrap();
        assert_eq!(ty.name, "IISInstallDriver");
        assert_eq!(crate::typelib::iid_text(&iid), "{6AB6BBD4-8C50-4F3D-9724-314F3D2478E9}");
        let signature = crate::automation_abi::encode(&iid, &ty).unwrap();
        assert_eq!(signature.len(), 824);
        assert_eq!(&signature[20..22], &[27, 20]);
        assert_eq!(ty.methods.len(), 20);
        for (name, slot) in [("Install", 10), ("Initialize", 11)] {
            let m = ty.methods.iter().find(|m| m.name == name).unwrap();
            assert_eq!((m.slot, m.callconv, m.result.vt), (Some(slot), 4, 25));
            let size: Option<u16> = m.arguments.iter().map(|p| p.stack_bytes.map(u16::from)).sum();
            assert_eq!(size, Some(16));
        }
        let helper = file("/ISBEW64.exe");
        let offset = super::long(helper, 0x3c).unwrap();
        assert_eq!(super::word(helper, offset + 4), Some(0x8664));
        assert!(package.registry.iter().any(|v| v.root == 18 && v.name == "Type"
            && v.key == r"SYSTEM\CurrentControlSet\Services\IDriverT"));
        assert!(package.registry.iter().any(|v| v.kind == 0 && v.name.is_empty()
            && v.key.ends_with(r"\Programmable")));
    }

    #[test]
    fn empty_file_hash_sentinel_is_size_bound() {
        let digest = anyos_std::crypto::md5(&[]);
        assert!(super::matches_file_hash(0, digest, [0; 16]));
        assert!(super::matches_file_hash(0, digest, digest));
        assert!(!super::matches_file_hash(1, digest, [0; 16]));
        assert!(!super::matches_file_hash(0, digest, [1; 16]));
    }

    #[test]
    fn only_equal_version_itanium_amd64_pairs_can_share_a_path() {
        let file = |machine: u16| {
            let mut data = vec![0; 128];
            data[..2].copy_from_slice(b"MZ");
            data[60] = 64;
            data[64..66].copy_from_slice(b"PE");
            data[68..70].copy_from_slice(&machine.to_le_bytes());
            data[86] = 2;
            data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
            (String::from("Bin/Helper.exe"), data)
        };
        let choose = |a, b, versions: &[&str]| {
            let mut files = vec![file(a), file(b)];
            super::select_architecture(&mut files, versions)?;
            Some(files)
        };
        for (a, b) in [(0x200, 0x8664), (0x8664, 0x200)] {
            assert_eq!(choose(a, b, &["1.2", "1.2"]), Some(vec![file(0x8664)]));
            assert!(choose(a, b, &["1.2", "2.0"]).is_none());
            assert!(choose(a, b, &["", ""]).is_none());
        }
        assert!(choose(0x8664, 0x8664, &["1", "1"]).is_none());
        assert!(choose(0x14c, 0x8664, &["1", "1"]).is_none());
    }

    #[test]
    fn sparse_hash_rows_use_their_own_column_count() {
        let pool = ["", "A", "B"];
        let mut db = Streams::new();
        let mut table = vec![0; 40];
        table[..8].copy_from_slice(&[1, 0, 2, 0, 0, 128, 0, 128]);
        table[8..12].copy_from_slice(&0x81020304u32.to_le_bytes());
        table[36..40].copy_from_slice(&0x85060708u32.to_le_bytes());
        db.insert("!MsiFileHash".into(), table.clone());
        let hashes = file_hashes(&db, &pool, 3).unwrap();
        assert_eq!(&hashes["A"][..4], &[4, 3, 2, 1]);
        assert_eq!(&hashes["B"][12..], &[8, 7, 6, 5]);
        for (index, bad) in [(0, 0), (0, 3), (2, 1), (4, 1)] {
            let mut invalid = table.clone();
            invalid[index] = bad;
            db.insert("!MsiFileHash".into(), invalid);
            assert!(file_hashes(&db, &pool, 3).is_none());
        }
    }

    #[test]
    fn embedded_target_names() {
        assert_eq!(
            target_name("HELLO~1.TXT|Hello World.txt", false),
            Some("Hello World.txt")
        );
        assert_eq!(
            target_name("FOLDER~1|My Folder:FOLDER~1", true),
            Some("My Folder")
        );
        assert_eq!(target_name("My Folder:.", true), Some("My Folder"));
        for invalid in [
            "|x",
            "x|",
            "x|y|z",
            "x|../y",
            "x|NUL.exe",
            "..|x",
            "x:../y",
            "a:b:c",
        ] {
            assert!(target_name(invalid, true).is_none());
        }
        assert!(target_name("a:b", false).is_none());
    }

    #[test]
    fn two_folders_and_an_alias() {
        let mut cab = vec![0u8; 52];
        cab[..4].copy_from_slice(b"MSCF");
        cab[16] = 52;
        cab[26] = 2;
        cab[28] = 3;
        for (index, folder) in [0, 1, 0].into_iter().enumerate() {
            let mut file = [0; 18];
            file[0] = 3;
            file[8] = folder;
            file[16] = b'a' + index as u8;
            cab.extend_from_slice(&file);
        }
        for (i, data) in [b"abc", b"xyz"].into_iter().enumerate() {
            let start = 36 + i * 8;
            cab[start] = cab.len() as u8;
            cab[start + 4] = 1;
            cab.extend_from_slice(&[0, 0, 0, 0, 3, 0, 3, 0]);
            cab.extend_from_slice(data);
        }
        cab[8] = cab.len() as u8;
        let files = cabinet(&cab).unwrap();
        assert_eq!(files["a"], b"abc");
        assert_eq!(files["b"], b"xyz");
        assert_eq!(files["c"], b"abc");
        for (offset, bad) in [(88, 2), (92, 1), (96, 2), (44, 1), (106, 1)] {
            let mut corrupt = cab.clone();
            corrupt[offset] = bad;
            assert!(cabinet(&corrupt).is_none());
        }
    }
}

#[test]
#[cfg(all(wxe_native_lzx, not(feature = "host")))]
#[ignore = "WXE_STREAM_MSI must point to the original trial MSI"]
fn trial_transaction_plan() {
    trial_plan(None, r"C:\Age of Empires III\");
    let selected = r"C:\Program Files (x86)\Microsoft Games\Age of Empires III Trial\";
    trial_plan(Some(selected), selected);
}

#[cfg(all(test, wxe_native_lzx, not(feature = "host")))]
fn trial_plan(install: Option<&str>, location: &str) {
    use std::cell::RefCell;
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
    // Model the completed live prefix. No package code is run by this test.
    let mut options = options::Options::parse(
        "ISSETUPDRIVEN=1 ARPSYSTEMCOMPONENT=1 ARPNOREMOVE=1 ARPNOMODIFY=1",
    ).unwrap();
    options.registry = true;
    options.deferred = true;
    options.immediate = true;
    options.cost_action = Some("SetARPINSTALLLOCATION".into());
    options.values.insert("ARPINSTALLLOCATION".into(), location.into());
    if let Some(dir) = install {
        options.values.insert("INSTALLDIR".into(), dir.into());
    }
    for name in ["CostingComplete", "ISSETUPFILESCOMPLETED", "CLEANUPUNINSTALLROLLBACK"] {
        options.values.insert(name.into(), "1".into());
    }

    let data = RefCell::new(Vec::new());
    let read = |at: usize, out: &mut [u8]| {
        out.copy_from_slice(&data.borrow()[at..at + out.len()]);
        true
    };
    let package = stream::plan_staged(
        file.metadata().unwrap().len() as usize,
        |at, out| {
            file.seek(SeekFrom::Start(at as u64)).ok()?;
            file.read_exact(out).ok()
        },
        700_000_000,
        |chunk| {
            data.borrow_mut().extend_from_slice(chunk);
            Some(())
        },
        |_| Some(&read),
        |db| {
            // A requested reboot must not be silently treated as an empty action.
            options.values.insert("ISSCHEDULEREBOOT".into(), "1".into());
            assert!(plan_with::<Vec<u8>>(db, &options, |_| panic!("unexpected payload")).is_none());
            options.values.remove("ISSCHEDULEREBOOT");
            Ok(options)
        },
    ).unwrap();
    assert_eq!(package.files.len(), 305);
    let game = alloc::format!("{}/age3.exe", folders::guest_path(location).unwrap());
    assert_eq!(package.selfreg, [r"C:\Windows\SysWOW64\msxml4.dll"]);
    assert_eq!(package.readonly.len(), 9);
    assert_eq!(package.script.len(), 6);
    assert!(package.files.iter().any(|(path, _)| path.eq_ignore_ascii_case(&game)));
    assert_eq!(package.overrides.len(), install.is_some() as usize);
}
