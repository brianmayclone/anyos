//! Shortcut rows become ordinary files in the transaction, so rollback and
//! removal need no separate path. The format is described in MS-SHLLINK.
use super::{registry, sequence::identifier, string_bytes, target_name, word, ComponentPaths, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

#[derive(Default)]
struct Link<'a> {
    target: String,
    description: &'a str,
    arguments: String,
    folder: String,
    icon: String,
    index: i32,
    show: u32,
    hotkey: u16,
}

fn encode(link: &Link) -> Option<Vec<u8>> {
    // The ANSI path of LinkInfo is mandatory. All paths here are ASCII.
    if !link.target.is_ascii() || link.target.len() >= 260 {
        return None;
    }
    let texts = [
        (0x4, link.description),
        (0x10, link.folder.as_str()),
        (0x20, link.arguments.as_str()),
        (0x40, link.icon.as_str()),
    ];
    let mut flags = 0x2u32 | 0x80; // LinkInfo, Unicode strings
    for (bit, text) in texts {
        if !text.is_empty() {
            flags |= bit;
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0x4cu32.to_le_bytes());
    out.extend_from_slice(&[1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&0x20u32.to_le_bytes());
    out.extend_from_slice(&[0; 28]); // times and size of the target are optional
    out.extend_from_slice(&link.index.to_le_bytes());
    out.extend_from_slice(&link.show.to_le_bytes());
    out.extend_from_slice(&link.hotkey.to_le_bytes());
    out.extend_from_slice(&[0; 10]);
    // VolumeID: fixed drive without a serial number or label.
    let volume = [17u32, 3, 0, 16].map(u32::to_le_bytes).concat();
    let path = 28 + volume.len() + 1;
    let suffix = path + link.target.len() + 1;
    for field in [suffix + 1, 28, 1, 28, path, 0, suffix] {
        out.extend_from_slice(&(field as u32).to_le_bytes());
    }
    out.extend_from_slice(&volume);
    out.push(0);
    out.extend_from_slice(link.target.as_bytes());
    out.extend_from_slice(&[0, 0]);
    for (_, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
        let bytes = string_bytes(text);
        let units = u16::try_from(bytes.len() / 2 - 1).ok()?;
        out.extend_from_slice(&units.to_le_bytes());
        out.extend_from_slice(&bytes[..bytes.len() - 2]);
    }
    out.extend_from_slice(&[0; 4]);
    Some(out)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    code: &str,
    paths: &ComponentPaths,
    files: &BTreeMap<&str, String>,
    directories: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
    mut taken: BTreeSet<String>,
) -> Option<Vec<(String, Vec<u8>)>> {
    let table = db.get("!Shortcut")?;
    // Installer 4 added four columns for localized resources.
    let width = if db.contains_key("!_Columns") {
        super::table_width(db, pool, "Shortcut")?
    } else {
        24
    };
    let n = table.len() / width;
    if !matches!(width, 24 | 32) || n * width != table.len() || n > 4096 {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut icons = BTreeSet::new();
    let mut result = Vec::new();
    for r in 0..n {
        let raw = |col: usize| word(table, 2 * (col * n + r));
        let text = |col: usize| pool.get(raw(col)?).copied();
        // Null and zero both select the default.
        let number = |col: usize| Some((raw(col)?.max(0x8000) ^ 0x8000) as u16);
        let id = text(0)?;
        if !identifier(id) || !ids.insert(id) {
            return None;
        }
        let (_, key, active, _) = paths.get(text(3)?)?;
        if !active {
            continue;
        }
        let expand = |value| registry::expand(value, files, directories, components);
        // A plain feature name marks an advertised shortcut. The files are
        // local, so it can point straight to the component's key file.
        let target = match text(4)? {
            value if value.contains('[') => expand(value)?,
            _ => files.get(key)?.clone(),
        };
        let mut link = Link {
            target,
            description: text(6)?.trim(),
            arguments: expand(text(5)?)?,
            show: match number(10)? {
                0 => 1,
                v @ (1 | 3 | 7) => v.into(),
                _ => return None,
            },
            hotkey: number(7)?,
            ..Link::default()
        };
        if !text(11)?.is_empty() {
            link.folder = directories.get(text(11)?)?.clone();
        }
        let icon = text(8)?;
        if !icon.is_empty() {
            let path = format!("Windows/Installer/{}/{icon}", code.to_ascii_uppercase());
            link.icon = format!("C:\\{}", path.replace('/', "\\"));
            link.index = i32::from(number(9)? as i16);
            if icons.insert(icon) {
                result.push((path, db.get(&format!("Icon.{icon}"))?.clone()));
            }
        }
        let parent = directories.get(text(1)?)?.strip_prefix("C:\\")?.replace('\\', "/");
        let path = format!("{parent}{}.lnk", target_name(text(2)?, false)?);
        if path.len() > 220 || !taken.insert(path.to_ascii_lowercase()) {
            return None;
        }
        result.push((path, encode(&link)?));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_describes_target_folder_and_icon() {
        let link = Link {
            target: r"C:\Demo\App.exe".into(),
            folder: r"C:\Demo\".into(),
            icon: r"C:\Demo\App.ico".into(),
            index: -3,
            show: 1,
            ..Link::default()
        };
        let data = encode(&link).unwrap();
        let long = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((long(0), long(0x14), long(0x3c)), (0x4c, 0xd2, 1));
        assert_eq!(long(0x38) as i32, -3);
        let info = 0x4c;
        let path = info + long(info + 16);
        assert!(data[path..].starts_with(b"C:\\Demo\\App.exe\0"));
        assert_eq!(data[info + long(info + 24)], 0);
        let strings = info + long(info);
        assert_eq!(data[strings..strings + 4], [8, 0, b'C', 0]);
        assert!(data.ends_with(&[b'o', 0, 0, 0, 0, 0]));
        assert!(encode(&Link { target: "C:\\\u{e4}".into(), ..Link::default() }).is_none());
    }
}
