//! Shortcut rows become ordinary files in the transaction, so rollback and
//! removal need no separate path.
use super::{registry, sequence::identifier, target_name, word, ComponentPaths, Streams};
use crate::shell_link::{encode, Link};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

/// Where the icons of a product are, for shortcuts and file types.
pub(super) fn icon_path(code: &str, icon: &str, all_users: bool) -> String {
    format!("{}/{}/{icon}", super::folders::icons(all_users), code.to_ascii_uppercase())
}

/// The icons of the class names. Shortcuts may have added some of them already.
pub(super) fn class_icons(db: &Streams, pool: &[&str], code: &str, all_users: bool, files: &mut Vec<(String, Vec<u8>)>) -> Option<()> {
    let rows = db.get("!ProgId").map_or(&[][..], |t| &t[..]);
    let n = rows.len() / 12;
    for r in 0..n {
        let icon = *pool.get(word(rows, 2 * (4 * n + r))?)?;
        let path = icon_path(code, icon, all_users);
        if !icon.is_empty() && !files.iter().any(|(known, _)| known.eq_ignore_ascii_case(&path)) {
            files.push((path, db.get(&format!("Icon.{icon}"))?.clone()));
        }
    }
    Some(())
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
    all_users: bool,
    versions: &mut Vec<(String, super::versioning::Rule)>,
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
            description: text(6)?.trim().into(),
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
            let path = icon_path(code, icon, all_users);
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
        versions.push((path.clone(), super::versioning::Rule::Shortcut));
        result.push((path, encode(&link)?));
    }
    Some(result)
}

// A shortcut from another installer can have different descriptions,
// icons or path encodings. Preserve it only for the same launch.
#[cfg(not(feature = "host"))]
pub(super) fn same_launch(old: &[u8], new: &[u8]) -> bool {
    use crate::shell_link::decode;
    let (Some(a), Some(b)) = (decode(old), decode(new)) else { return false };
    a.target.as_bytes().get(1..3) == Some(b":\\")
        && a.target.eq_ignore_ascii_case(&b.target)
        && a.arguments == b.arguments
        && a.folder.eq_ignore_ascii_case(&b.folder)
        && a.show == b.show
        && a.hotkey == b.hotkey
}
