//! Properties with a value that the package itself fixes. Formatted fields may
//! name them. A property that an action, a search or the caller can change is
//! left out: a removal could not work out its value again.
use super::{action_width, options::Options, word, Streams};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, vec::Vec};

/// Names that the installer itself fills in. Text that uses one of them must
/// not silently lose it.
const INSTALLER: [&str; 24] = [
    "AdminUser", "COMPUTERNAME", "ComputerName", "Date", "Installed", "Intel", "Intel64",
    "LogonUser", "MsiAMD64", "Msix64", "OriginalDatabase", "PhysicalMemory", "Privileged",
    "ProductState", "ScreenX", "ScreenY", "ServicePackLevel", "SourceDir", "SystemLanguageID",
    "Time", "UserLanguageID", "UserSID", "VersionMsi", "WindowsBuild",
];

/// Whether the installer itself defines this name.
pub(super) fn installer(name: &str) -> bool {
    INSTALLER.contains(&name)
}

/// Texts of the package that become a part of the registry or of an INI file.
pub(super) fn texts<'a>(db: &Streams, pool: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut texts = Vec::new();
    for (name, width, columns) in
        [("!Registry", 12, 2..5), ("!RemoveRegistry", 10, 2..4), ("!IniFile", 16, 3..6), ("!RemoveIniFile", 16, 3..6)]
    {
        let table = db.get(name).map_or(&[][..], |t| &t[..]);
        let n = table.len() / width;
        for at in columns.start * n..columns.end * n {
            texts.push(*pool.get(word(table, 2 * at)?)?);
        }
    }
    Some(texts)
}

/// Whether one of these texts names the directory of the package.
pub(super) fn reads_source(db: &Streams, pool: &[&str]) -> Option<bool> {
    Some(texts(db, pool)?.iter().any(|text| text.contains("[SourceDir]")))
}

/// References in these texts to properties that
/// nothing defines. Windows Installer replaces them with an empty text.
pub(super) fn undefined<'a>(
    db: &Streams,
    pool: &[&'a str],
    options: &Options,
) -> Option<BTreeSet<&'a str>> {
    let mut defined = BTreeSet::new();
    let mut take = |name: &str, width: usize, column: usize| {
        let Some(table) = db.get(name) else { return Some(()) };
        let n = table.len() / width;
        for r in 0..n {
            defined.insert(*pool.get(word(table, 2 * (column * n + r))?)?);
        }
        Some(())
    };
    take("!Property", 4, 0)?;
    take("!Directory", 6, 0)?;
    take("!AppSearch", 4, 0)?;
    take("!Upgrade", 16, 7)?;
    if db.get("!CustomAction").is_some_and(|t| !t.is_empty()) {
        // The source of types 35 and 51 is the name that they set.
        take("!CustomAction", action_width(db, pool)?, 2)?;
    }
    let mut result = BTreeSet::new();
    for text in texts(db, pool)? {
        for part in text.split('[').skip(1) {
            let Some((name, _)) = part.split_once(']') else { continue };
            if super::sequence::identifier(name)
                && !defined.contains(name)
                && options.get(name).is_none()
                && super::folders::canonical(name).is_none()
                && !INSTALLER.contains(&name)
                && !name.starts_with("Version")
            {
                result.insert(name);
            }
        }
    }
    Some(result)
}

/// Files in these texts without a File row. Files
/// that exist but are not installed are left out, so that they stay an error.
pub(super) fn missing_files<'a>(db: &Streams, pool: &[&'a str]) -> Option<BTreeSet<&'a str>> {
    let mut known = BTreeSet::new();
    if let Some(table) = db.get("!File") {
        for r in 0..super::media::sequences(db, pool)?.len() {
            known.insert(*pool.get(word(table, 2 * r)?)?);
        }
    }
    let mut result = BTreeSet::new();
    for text in texts(db, pool)? {
        for part in text.split('[').skip(1) {
            let Some((token, _)) = part.split_once(']') else { continue };
            let Some(id) = token.strip_prefix(['#', '!']) else { continue };
            if super::sequence::identifier(id) && !known.contains(id) {
                result.insert(id);
            }
        }
    }
    Some(result)
}

pub(super) fn fixed<'a>(
    db: &Streams,
    pool: &[&'a str],
    options: &Options,
) -> Option<BTreeMap<&'a str, String>> {
    if options.session {
        // The live session has delivered every value.
        let names = super::session::formatted(db, pool)?.into_iter();
        let value = |name| Some((name, super::session::value(db, pool, options, name)?.into()));
        return Some(names.filter_map(value).collect());
    }
    let text = |table: &[u8], at: usize| pool.get(word(table, at)?).copied();
    let mut changing = BTreeSet::new();
    let mut searched = BTreeSet::new();
    let mut missing = BTreeSet::new();
    if let Some(table) = db.get("!CustomAction").filter(|t| !t.is_empty()) {
        // Action, Type, Source and Target. Type 51 sets the property "Source".
        let n = table.len() / action_width(db, pool)?;
        for r in 0..n {
            if word(table, 2 * (n + r))? & 0x3f == 51 {
                changing.insert(text(table, 2 * (2 * n + r))?);
            }
        }
    }
    let mut result = BTreeMap::new();
    if let Some(table) = db.get("!AppSearch") {
        for r in 0..table.len() / 4 {
            let name = text(table, 2 * r)?;
            // The search is over. Without a result the package's value stays.
            match options.search.as_ref().and_then(|s| s.values.get(name)) {
                Some(None) => _ = missing.insert(name),
                Some(Some(value)) if !changing.contains(name) => {
                    result.insert(name, value.clone());
                    searched.insert(name);
                }
                _ => _ = searched.insert(name),
            }
        }
    }
    let table = db.get("!Property")?;
    let n = table.len() / 4;
    for r in 0..n {
        let (name, value) = (text(table, 2 * r)?, text(table, 2 * (n + r))?);
        if !changing.contains(name) && !searched.contains(name) && options.get(name).is_none_or(|v| v == value) {
            result.insert(name, value.into());
        }
        missing.remove(name);
    }
    for name in missing {
        if !changing.contains(name) && options.get(name).is_none() {
            result.insert(name, String::new());
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_constant_properties_are_fixed() {
        let pool = ["", "Set", "Constant", "1.0", "Assigned", "Found", "Given", "Sign", "CustomAction", "Action", "Type", "Source", "Target"];
        let table = |v: &[u16]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let mut columns = Vec::new();
        for part in [[8; 4], [0x8001, 0x8002, 0x8003, 0x8004], [9, 10, 11, 12], [0x8800, 0x8002, 0x8800, 0x8800]] {
            columns.extend(table(&part));
        }
        let db = Streams::from([
            ("!_Columns".into(), columns),
            ("!Property".into(), table(&[2, 4, 5, 6, 3, 3, 3, 3])),
            ("!CustomAction".into(), table(&[1, 0x8000 + 51, 4, 3])),
            ("!AppSearch".into(), table(&[5, 7])),
        ]);
        let mut options = Options::default();
        options.values.insert("Given".into(), "2.0".into());
        let found = fixed(&db, &pool, &options).unwrap();
        assert_eq!(found, BTreeMap::from([("Constant", String::from("1.0"))]));
        options.values.insert("Given".into(), "1.0".into());
        assert_eq!(fixed(&db, &pool, &options).unwrap().len(), 2);
        let place = String::from("C:\\Found");
        options.search = Some(super::super::appsearch::Search {
            values: BTreeMap::from([("Found".into(), Some(place.clone()))]),
            ..Default::default()
        });
        let found = fixed(&db, &pool, &options).unwrap();
        assert_eq!((found.len(), found.get("Found")), (3, Some(&place)));
        options.search.as_mut().unwrap().values.insert("Found".into(), None);
        assert_eq!(fixed(&db, &pool, &options).unwrap().get("Found"), Some(&"1.0".into()));
        let mut db = db;
        db.insert("!Property".into(), table(&[2, 3]));
        assert_eq!(fixed(&db, &pool, &options).unwrap().get("Found"), Some(&String::new()));
        // An action may still change it.
        db.insert("!CustomAction".into(), table(&[1, 0x8000 + 51, 5, 3]));
        assert!(!fixed(&db, &pool, &options).unwrap().contains_key("Found"));
    }
}
