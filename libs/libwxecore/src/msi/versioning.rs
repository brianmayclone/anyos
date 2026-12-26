//! Files that are already there when a package brings its own.
//!
//! Windows Installer compares versions: a newer file replaces an older one,
//! an equal or newer one stays. A file with a version wins over one without.
//! Whoever had the file first keeps it, so removing the package leaves it.
//! Two different files without versions are not decided here.

#[cfg(not(feature = "host"))]
use alloc::collections::BTreeSet;
use alloc::{string::String, vec::Vec};
#[cfg(not(feature = "host"))]
use anyos_std::fs;

#[cfg(not(feature = "host"))]
use super::transaction::{check, read};

/// Names of files that a product found and that stay when it is removed.
#[cfg(not(feature = "host"))]
pub(super) const SHARED: &str = "wxe-shared.txt";
#[cfg(not(feature = "host"))]
const MAX_SHARED: usize = 4 * 1024 * 1024;
#[cfg(not(feature = "host"))]
const MAX_IMAGE: usize = 256 * 1024 * 1024;

pub(crate) type Version = [u16; 4];

/// What the File table says about the version of a file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Rule {
    Version(Version),
    /// Goes with another file, named by its path in the package.
    Follows(String),
}

/// A file at the target of a package file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Present {
    Keep,
    Replace,
}

pub(crate) fn parse(text: &str) -> Option<Version> {
    let mut version = [0; 4];
    let mut parts = text.split('.');
    for (field, part) in version.iter_mut().zip(parts.by_ref()) {
        *field = part.parse().ok()?;
    }
    (!text.is_empty() && parts.next().is_none()).then_some(version)
}

/// The rules for the paths of a package. `rows` holds the identifier, the
/// path and the Version column of every file that is going to be installed.
pub(super) fn rules(rows: &[(&str, String, &str)]) -> Vec<(String, Rule)> {
    rows.iter()
        .filter_map(|(id, path, text)| {
            let rule = match parse(text) {
                Some(version) => Rule::Version(version),
                None => {
                    let (_, parent, _) = rows.iter().find(|(other, _, _)| other == text && other != id)?;
                    Rule::Follows(parent.clone())
                }
            };
            Some((path.clone(), rule))
        })
        .collect()
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?) as usize)
}

fn long(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

/// The file version in the version resource of a program or library.
pub(super) fn image_version(data: &[u8]) -> Option<Version> {
    if data.get(..2)? != b"MZ" {
        return None;
    }
    let pe = long(data, 0x3c)?;
    if data.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let (sections, optional) = (word(data, pe + 6)?, pe + 24);
    let directories = optional + if word(data, optional)? == 0x20b { 112 } else { 96 };
    let table = optional + word(data, pe + 20)?;
    let offset = |rva: usize| {
        (0..sections).find_map(|i| {
            let at = table + 40 * i;
            let (start, size, raw) = (long(data, at + 12)?, long(data, at + 16)?, long(data, at + 20)?);
            (rva >= start && rva - start < size).then(|| raw.checked_add(rva - start))?
        })
    };
    let root = offset(long(data, directories + 16)?)?;
    // Type 16, then the first name and the first language.
    let mut node = root;
    for level in 0..3 {
        let named = word(data, node + 12)?;
        let count = named + word(data, node + 14)?;
        let entry = (0..count).map(|i| node + 16 + 8 * i).find(|&at| level != 0 || long(data, at) == Some(16))?;
        let next = long(data, entry + 4)?;
        if (next >> 31 != 0) != (level < 2) {
            return None;
        }
        node = root.checked_add(next & 0x7fff_ffff)?;
    }
    let info = offset(long(data, node)?)?;
    // Three words, the name "VS_VERSION_INFO" and padding come first.
    let fixed = info.checked_add(40)?;
    if long(data, fixed)? != 0xfeef_04bd {
        return None;
    }
    let part = |at| word(data, fixed + at).map(|v| v as u16);
    Some([part(10)?, part(8)?, part(14)?, part(12)?])
}

#[cfg(not(feature = "host"))]
fn file_version(path: &str) -> Option<Version> {
    image_version(&read(path, MAX_IMAGE)?)
}

/// What happens to the file at `dir`/`name`. None: it cannot be decided.
#[cfg(not(feature = "host"))]
pub(super) fn decide(
    dir: &str,
    name: &str,
    versions: &[(String, Rule)],
    same: impl FnOnce(&str) -> bool,
) -> Option<Present> {
    let rule = |name: &str| versions.iter().find(|(path, _)| path.eq_ignore_ascii_case(name)).map(|(_, rule)| rule);
    let path = alloc::format!("{dir}/{name}");
    check(&path, 0)?;
    let compare = |path: &str, new: &Version| match file_version(path) {
        Some(old) if old >= *new => Present::Keep,
        _ => Present::Replace,
    };
    match rule(name) {
        Some(Rule::Version(new)) => Some(compare(&path, new)),
        Some(Rule::Follows(parent)) => {
            let Some(Rule::Version(new)) = rule(parent) else { return None };
            let parent = alloc::format!("{dir}/{parent}");
            Some(if check(&parent, 0).is_some() { compare(&parent, new) } else { Present::Replace })
        }
        None => (file_version(&path).is_some() || same(&path)).then_some(Present::Keep),
    }
}

/// The paths, in small letters, that installed products share with others.
#[cfg(not(feature = "host"))]
pub(super) fn shared(drive: &str) -> Option<BTreeSet<String>> {
    let base = alloc::format!("{drive}/Program Files (x86)");
    let mut names = BTreeSet::new();
    if check(&base, 1).is_none() {
        return Some(names);
    }
    for entry in fs::read_dir(&base).ok()? {
        let path = alloc::format!("{base}/{}/{SHARED}", entry.name);
        if entry.file_type != 1 || entry.is_symlink || check(&path, 0).is_none() {
            continue;
        }
        let text = String::from_utf8(read(&path, MAX_SHARED)?).ok()?;
        names.extend(text.lines().map(str::to_ascii_lowercase));
    }
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_companions() {
        assert_eq!(parse("14.52.37029.0"), Some([14, 52, 37029, 0]));
        assert_eq!(parse("6.1"), Some([6, 1, 0, 0]));
        for bad in ["", "1.2.3.4.5", "main.dll", "1.x", "70000"] {
            assert_eq!(parse(bad), None);
        }
        let rows = [
            ("main", String::from("a/main.dll"), "1.2"),
            ("help", String::from("a/main.chm"), "main"),
            ("text", String::from("a/read.me"), ""),
        ];
        assert_eq!(
            rules(&rows),
            [
                ("a/main.dll".into(), Rule::Version([1, 2, 0, 0])),
                ("a/main.chm".into(), Rule::Follows("a/main.dll".into())),
            ]
        );
    }

    #[test]
    fn broken_images_have_no_version() {
        let mut image = vec![0u8; 512];
        assert_eq!(image_version(&image), None);
        image[..2].copy_from_slice(b"MZ");
        image[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(image_version(&image), None);
        assert_eq!(image_version(b"MZ"), None);
    }
}
