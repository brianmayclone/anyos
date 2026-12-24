//! Fonts of the Font table. RegisterFonts lists an installed font for every
//! program. Without a title of its own the row takes the one from the file,
//! which the worker reads once the font is on the disk.
use super::{folders, registry::Value, word, ComponentPaths, Streams};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

/// An installed font file with the title from the package, if it has one.
#[derive(Debug, PartialEq)]
pub(super) struct Font {
    pub path: String,
    pub title: String,
}

pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    paths: &ComponentPaths,
    owners: &BTreeMap<&str, &str>,
    installed: &BTreeMap<&str, String>,
) -> Option<Vec<Font>> {
    let table = db.get("!Font").map_or(&[][..], |t| &t[..]);
    let n = table.len() / 4;
    if n > 1024 || n * 4 != table.len() {
        return None;
    }
    let mut result: Vec<Font> = Vec::new();
    for r in 0..n {
        let file = *pool.get(word(table, 2 * r)?)?;
        let title = *pool.get(word(table, 2 * (n + r))?)?;
        if !paths.get(*owners.get(file)?)?.2 {
            continue;
        }
        let path = installed.get(file)?;
        if title.len() > 200
            || title.chars().any(char::is_control)
            || result.iter().any(|f| f.path.eq_ignore_ascii_case(path))
        {
            return None;
        }
        result.push(Font { path: path.clone(), title: title.into() });
    }
    Some(result)
}

/// The registration of a font below HKEY_LOCAL_MACHINE.
pub(super) fn value(font: &Font, bytes: &[u8]) -> Option<Value> {
    let name = if font.title.is_empty() {
        let suffix = if bytes.starts_with(b"OTTO") { "OpenType" } else { "TrueType" };
        format!("{} ({suffix})", full_name(bytes)?)
    } else {
        font.title.clone()
    };
    // Files in the font folder are listed without their directory.
    let folder = folders::resolve("FontsFolder")?;
    let file = match font.path.split_at_checked(folder.len()) {
        Some((dir, file)) if dir.eq_ignore_ascii_case(folder) && !file.contains('\\') => file,
        _ => &font.path,
    };
    Some(Value {
        root: 18,
        key: r"Software\Microsoft\Windows NT\CurrentVersion\Fonts".into(),
        name,
        kind: 1,
        data: file.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
    })
}

fn short(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize)
}

fn int(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// Name 4 of a single font, in English for Windows.
fn full_name(font: &[u8]) -> Option<String> {
    if !matches!(font.get(..4)?, [0, 1, 0, 0] | b"OTTO" | b"true") {
        return None;
    }
    let entry = (0..short(font, 4)?.min(256))
        .map(|i| 12 + 16 * i)
        .find(|&at| font.get(at..at + 4) == Some(b"name"))?;
    let start = int(font, entry + 8)?;
    let table = font.get(start..start.checked_add(int(font, entry + 12)?)?)?;
    let strings = short(table, 4)?;
    for i in 0..short(table, 2)?.min(4096) {
        let at = 6 + 12 * i;
        let field = |n: usize| short(table, at + 2 * n);
        if (field(0)?, field(2)?, field(3)?) != (3, 0x409, 4) {
            continue;
        }
        let from = strings + field(5)?;
        let units: Vec<u16> = table
            .get(from..from + field(4)?)?
            .chunks_exact(2)
            .map(|p| u16::from_be_bytes([p[0], p[1]]))
            .collect();
        let name = String::from_utf16(&units).ok()?;
        // The registry side of the worker only takes plain names.
        let plain = !name.is_empty() && name.len() <= 200 && name.bytes().all(|b| (32..127).contains(&b));
        return plain.then_some(name);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(platform: u16, language: u16, id: u16) -> Vec<u8> {
        let mut out = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        out.extend(b"name\0\0\0\0");
        out.extend(28u32.to_be_bytes());
        out.extend((18 + 18u32).to_be_bytes());
        for v in [0, 1, 18, platform, 1, language, id, 18, 0] {
            out.extend(u16::to_be_bytes(v));
        }
        out.extend("Demo Mono".encode_utf16().flat_map(u16::to_be_bytes));
        out
    }

    #[test]
    fn the_registration_carries_the_title_of_the_file() {
        let row = |path: &str, title: &str| Font { path: path.into(), title: title.into() };
        let plain = row(r"C:\Windows\Fonts\demo.ttf", "");
        let found = value(&plain, &font(3, 0x409, 4)).unwrap();
        assert_eq!((found.root, found.kind, found.name.as_str()), (18, 1, "Demo Mono (TrueType)"));
        assert_eq!(found.data.len(), 2 * "demo.ttf\0".len());
        let titled = value(&row(r"C:\Program Files\X\a.fon", "Demo (All res)"), &[]).unwrap();
        assert_eq!(titled.name, "Demo (All res)");
        assert_eq!(titled.data.len(), 2 * "C:\\Program Files\\X\\a.fon\0".len());
        for bad in [font(1, 0x409, 4), font(3, 0x407, 4), font(3, 0x409, 1), Vec::new()] {
            assert!(value(&plain, &bad).is_none());
        }
        let whole = font(3, 0x409, 4);
        for n in 0..whole.len() {
            assert!(value(&plain, &whole[..n]).is_none());
        }
    }
}
