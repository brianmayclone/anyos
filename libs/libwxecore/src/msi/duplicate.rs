//! DuplicateFiles is a declarative extension of the checked file plan.
//! All copies come from cabinet data and share the regular transaction,
//! including verification, rollback, receipt replay and uninstall.
use super::{drive_dir, folders, relative_dir, target_name, word, ComponentPaths, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

pub(super) fn append<T: super::Content>(
    db: &Streams,
    pool: &[&str],
    paths: &ComponentPaths,
    aliases: &folders::Aliases,
    overrides: &folders::Overrides,
    root: Option<&str>,
    scheduled: bool,
    folders: &[String],
    rows: usize,
    files: &mut Vec<(String, T)>,
) -> Option<()> {
    let Some(table) = db.get("!DuplicateFile").filter(|t| !t.is_empty()) else {
        return Some(());
    };
    let count = table.len() / 10;
    if !scheduled || count > 512 || table.len() != count * 10 {
        return None;
    }
    let text = |b: &[u8], i| pool.get(word(b, i)?).copied();
    // plan() appended the active File rows in database order. Never let a
    // DuplicateFile key refer to another copy, a disk path or arbitrary data.
    let originals = db.get("!File")?;
    let mut sources = BTreeMap::new();
    let mut next = 0;
    for r in 0..rows {
        let id = text(originals, 2 * r)?;
        let owner = text(originals, 2 * (rows + r))?;
        let source = paths.get(owner)?.2.then(|| {
            next += 1;
            next - 1
        });
        if id.is_empty() || sources.insert(id, source).is_some() {
            return None;
        }
    }
    if next != files.len() {
        return None;
    }
    let dirs = db.get("!Directory")?;
    let n = dirs.len() / 6;
    let mut tree = BTreeMap::new();
    for r in 0..n {
        tree.insert(
            text(dirs, 2 * r)?,
            (text(dirs, 2 * (n + r))?, text(dirs, 2 * (2 * n + r))?),
        );
    }

    // Bound the expanded plan, not just its individual cabinet inputs.
    let mut budget = i32::MAX as usize; // like the whole package, see scratch.rs
    for (_, data) in files.iter() {
        budget = budget.checked_sub(data.len())?;
    }
    let mut keys = BTreeSet::new();
    let mut copies: Vec<(String, usize)> = Vec::new();
    for r in 0..count {
        let field = |col: usize| text(table, 2 * (col * count + r));
        let key = field(0)?;
        let owner = field(1)?;
        let source = *sources.get(field(2)?)?;
        if key.is_empty() || !keys.insert(key) {
            return None;
        }
        if !paths.get(owner)?.2 {
            continue;
        }
        let index = source?;
        let (original, data) = files.get(index)?;
        // The later PE architecture selection can discard a cabinet row.
        // Never duplicate such an ambiguous source by its raw row index.
        if files.iter().enumerate().any(|(i, (name, _))| {
            i != index && name.eq_ignore_ascii_case(original)
        }) {
            return None;
        }
        let (parent, name) = original.rsplit_once('/').unwrap_or(("", original));
        let name = match field(3)? {
            "" => name,
            value => target_name(value, false)?,
        };
        // Only Directory identifiers can resolve to a guest destination.
        // Never reinterpret an unrecognized property as an absolute path.
        let dir = match field(4)? {
            "" => String::from(parent),
            id => match root {
                Some(base) => relative_dir(&tree, id, &mut Some(base), aliases)?,
                None => drive_dir(&tree, aliases, overrides, id)?,
            },
        };
        let path = if dir.is_empty() {
            name.into()
        } else {
            format!("{dir}/{name}")
        };
        if original.eq_ignore_ascii_case(&path) {
            continue;
        }
        if path.len() > 220
            || files.iter().any(|(s, _)| s.eq_ignore_ascii_case(&path))
            || copies.iter().any(|(s, _)| s.eq_ignore_ascii_case(&path))
            || folders.iter().any(|s| s.eq_ignore_ascii_case(&path))
        {
            return None;
        }
        budget = budget.checked_sub(data.len())?;
        copies.push((path, index));
    }
    for (path, index) in copies {
        files.push((path, files[index].1.clone()));
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    // MSI table streams are column-major string pool indices.
    fn table<const N: usize>(rows: &[[u16; N]]) -> Vec<u8> {
        (0..N)
            .flat_map(|i| rows.iter().flat_map(move |r| r[i].to_le_bytes()))
            .collect()
    }

    fn plan(rows: &[[u16; 5]], scheduled: bool) -> Option<Vec<(String, Vec<u8>)>> {
        let pool = [
            "",
            "Source",
            "Active",
            "Inactive",
            "TARGETDIR",
            "SourceDir",
            "ProgramFilesFolder",
            ".",
            "App",
            "Bin",
            "Demo",
            "bin",
            "First",
            "Second",
            "COPY~1.EXE|Copy.exe",
            "Original.exe",
            "../escape",
            "Foreign",
            "Unrelated",
            "OFF",
            "COPY.EXE",
        ];
        let db = Streams::from([
            ("!File".into(), table(&[[19, 3], [1, 2]])),
            ("!DuplicateFile".into(), table(rows)),
            (
                "!Directory".into(),
                table(&[[4, 0, 5], [6, 4, 7], [8, 6, 10], [9, 8, 11], [17, 6, 18]]),
            ),
        ]);
        let components = ComponentPaths::from([
            ("Active", (String::new(), "Source", true, 0)),
            ("Inactive", (String::new(), "OFF", false, 0)),
        ]);
        let mut files = vec![("Original.exe".into(), vec![1, 2, 3])];
        append(
            &db,
            &pool,
            &components,
            &folders::Aliases::new(),
            &folders::Overrides::new(),
            Some("Demo"),
            scheduled,
            &[],
            2,
            &mut files,
        )?;
        Some(files)
    }

    #[test]
    fn filename_folder_and_component_selection() {
        let files = plan(&[[12, 2, 1, 14, 0], [13, 2, 1, 0, 9]], true).unwrap();
        assert_eq!(files[1], ("Copy.exe".into(), vec![1, 2, 3]));
        assert_eq!(files[2], ("bin/Original.exe".into(), vec![1, 2, 3]));
        let same = plan(&[[12, 2, 1, 15, 8], [13, 3, 1, 14, 9]], true).unwrap();
        assert_eq!(same.len(), 1);
    }

    #[test]
    fn reject_invalid_or_ambiguous_destinations() {
        let valid = [12, 2, 1, 14, 9];
        assert!(plan(&[valid], false).is_none());
        for row in [
            [12, 2, 1, 14, 8],  // duplicate row key
            [13, 2, 1, 20, 9],  // case-insensitive collision
            [13, 2, 1, 16, 8],  // traversal
            [13, 2, 1, 14, 17], // outside application root
            [13, 2, 1, 14, 18], // not a Directory identifier
            [13, 2, 19, 14, 8], // source component inactive
            [13, 2, 12, 14, 8], // copy is not a File identifier
            [13, 2, 1, 65535, 9],
        ] {
            assert!(plan(&[valid, row], true).is_none(), "{row:?}");
        }
    }

    #[cfg(not(feature = "host"))]
    #[test]
    fn late_publish_failure_rolls_back_both_files() {
        use super::super::transaction::{transaction_with_publish, verify_at};
        let files = plan(&[[12, 2, 1, 14, 9]], true).unwrap();
        let base = std::env::temp_dir().join(format!("msi-dup-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        let app = base.join("Demo");
        let dir = app.to_str().unwrap();
        let run = |remove, publish| {
            transaction_with_publish(dir, &files, &[], remove, |_| true, || publish)
        };
        assert!(run(false, false).is_err());
        assert!(!app.exists());
        run(false, true).unwrap();
        assert_eq!(std::fs::read(app.join("bin/Copy.exe")).unwrap(), [1, 2, 3]);
        assert!(run(true, false).is_err());
        verify_at(dir, None, &files, &[]).unwrap();
        run(true, true).unwrap();
        assert!(!app.exists());
        std::fs::remove_dir(base).unwrap();
    }
}
