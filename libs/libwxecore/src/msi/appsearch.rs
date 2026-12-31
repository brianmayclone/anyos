//! Read-only costing for explicit Registry and Directory AppSearch rows.
//! The caller supplies the registry implementation and its security context.
use super::{sequence::identifier, strings, word, Streams};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

// Values below 0x20 identify registry hives with a WOW64 view.
pub(super) const DIRECTORY: u32 = 0x20;
const FILE_PARENT: u32 = 0x21;
const FILE: u32 = 0x22;
/// The key path of a component of an installed product.
pub(super) const COMPONENT: u32 = 0x23;
/// A file below a directory. The name is "depth|file|oldest|newest version".
pub(super) const TREE: u32 = 0x24;

#[derive(Default, Clone)]
pub(super) struct Search {
    pub values: BTreeMap<String, Option<String>>,
    pub unsupported: usize,
}

fn format_value(kind: u32, bytes: &[u8]) -> Option<String> {
    match kind {
        1 | 2 if bytes.len() % 2 == 0 => {
            let mut units: Vec<_> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            if units.last() == Some(&0) {
                units.pop();
            }
            if units.contains(&0) {
                return None;
            }
            let mut value = String::from_utf16(&units).ok()?;
            if kind == 2 {
                value.insert_str(0, "#%");
            } else if value.starts_with('#') {
                value.insert(0, '#');
            }
            Some(value)
        }
        4 => Some(format!("#{}", i32::from_le_bytes(bytes.try_into().ok()?))),
        3 => {
            use core::fmt::Write;
            let mut value = String::from("#x");
            for b in bytes {
                write!(value, "{b:02X}").ok()?;
            }
            Some(value)
        }
        _ => None,
    }
}

// RegLocator keys can include package properties (for example
// "[ProductLanguage]"). Expand once, without reinterpreting substituted
// text as another format expression or an environment reference.
fn expand(template: &str, props: &BTreeMap<&str, &str>) -> Option<String> {
    let mut result = String::new();
    let mut rest = template;
    while let Some((literal, suffix)) = rest.split_once('[') {
        let (key, tail) = suffix.split_once(']')?;
        if literal.contains(']') || !identifier(key) {
            return None;
        }
        let value = props.get(key)?;
        if result.len() + literal.len() + value.len() >= 480 {
            return None;
        }
        result.push_str(literal);
        result.push_str(value);
        rest = tail;
    }
    if rest.contains(']') || result.len() + rest.len() >= 480 {
        return None;
    }
    result.push_str(rest);
    (!result.contains('\0')).then_some(result)
}

pub(super) fn query(
    db: &Streams,
    options: &super::options::Options,
    mut read: impl FnMut(u32, &str, &str) -> Result<Option<(u32, Vec<u8>)>, u32>,
) -> Result<Search, u32> {
    let mut result = Search::default();
    let Some(table) = db.get("!AppSearch").filter(|b| !b.is_empty()) else {
        return Ok(result);
    };
    let pool = strings(db).ok_or(1620u32)?;
    let text = |b: &[u8], off| {
        word(b, off)
            .and_then(|i| pool.get(i).copied())
            .ok_or(1620u32)
    };
    let mut props = BTreeMap::new();
    if let Some(data) = db.get("!Property") {
        let n = data.len() / 4;
        if data.len() != 4 * n || n > 16384 {
            return Err(1620);
        }
        for i in 0..n {
            props.insert(text(data, 2 * i)?, text(data, 2 * (n + i))?);
        }
    }
    for (k, v) in &options.values {
        props.insert(k.as_str(), v.as_str());
    }
    for id in ["ProgramFilesFolder", "ProgramFiles64Folder", "CommonFilesFolder", "CommonFiles64Folder",
        "CommonAppDataFolder", "SystemFolder"]
    {
        if let Some(path) = super::folders::resolve(id) {
            props.insert(id, path);
        }
    }
    props.insert("WindowsFolder", r"C:\Windows\");
    props.insert("System64Folder", r"C:\Windows\System32\");
    props.insert("AppDataFolder", r"%APPDATA%\");
    props.insert("LocalAppDataFolder", r"%LOCALAPPDATA%\");
    // A Signature constrains only the matching locator. Leave unrelated
    // registry searches usable in packages with a mixed AppSearch table.
    let mut signatures = BTreeMap::new();
    if let Some(data) = db.get("!Signature") {
        let n = data.len() / 26;
        if n > 1024 || n * 26 != data.len() {
            return Err(1620);
        }
        for r in 0..n {
            let id = text(data, 2 * r)?;
            let filename = text(data, 2 * (n + r))?;
            let versions = [text(data, 2 * (2 * n + r))?, text(data, 2 * (3 * n + r))?];
            let known = (0..4).all(|c| super::long(data, 8 * n + 4 * (c * n + r)) == Some(0))
                && versions.iter().all(|v| v.is_empty() || super::versioning::parse(v).is_some());
            let name = known.then(|| super::target_name(filename, false)).flatten();
            // A file with a wanted language can only be ruled out by its name.
            let any = word(data, 24 * n + 2 * r) == Some(0);
            if !identifier(id) || signatures.insert(id, name.map(|name| (name, versions, any))).is_some() {
                return Err(1620);
            }
        }
    }
    let dr = db.get("!DrLocator").map(Vec::as_slice).unwrap_or_default();
    let count = dr.len() / 8;
    if count > 1024 || dr.len() != count * 8 {
        return Err(1620);
    }
    let mut directories = BTreeMap::new();
    for i in 0..count {
        let id = text(dr, 2 * i)?;
        let parent = text(dr, 2 * (count + i))?;
        let path = text(dr, 2 * (count * 2 + i))?;
        let depth = word(dr, 2 * (count * 3 + i)).ok_or(1620u32)?;
        if !identifier(id) || directories.insert(id, (parent, path, depth)).is_some() {
            return Err(1620);
        }
    }
    let loc = db.get("!RegLocator").map(Vec::as_slice).unwrap_or_default();
    let n = loc.len() / 10;
    let rows = table.len() / 4;
    if n > 1024 || rows > 1024 || loc.len() != 10 * n || table.len() != 4 * rows {
        return Err(1620);
    }
    let mut locators = BTreeMap::new();
    for i in 0..n {
        let id = text(loc, 2 * i)?;
        let root = word(loc, 2 * (n + i)).ok_or(1620u32)? ^ 0x8000;
        let key = text(loc, 2 * (2 * n + i))?;
        let name = text(loc, 2 * (3 * n + i))?;
        let ty = word(loc, 2 * (4 * n + i)).ok_or(1620u32)? ^ 0x8000;
        if !identifier(id) || locators.insert(id, (root, key, name, ty)).is_some() {
            return Err(1620);
        }
    }
    let located = db.get("!CompLocator").map(Vec::as_slice).unwrap_or_default();
    let n = located.len() / 6;
    if n > 1024 || located.len() != 6 * n {
        return Err(1620);
    }
    let mut components = BTreeMap::new();
    for i in 0..n {
        let id = text(located, 2 * i)?;
        let component = text(located, 2 * (n + i))?;
        // The path of the key file or, with type 0, its directory
        let kind = super::word(located, 2 * (2 * n + i)).ok_or(1620u32)?;
        if !identifier(id) || !super::product_code(component) || components.insert(id, (component, kind)).is_some() {
            return Err(1620);
        }
    }
    // Signature, file in the Windows directory, section, key, field and type.
    let ini = db.get("!IniLocator").map(Vec::as_slice).unwrap_or_default();
    let n = ini.len() / 12;
    if n > 1024 || ini.len() != 12 * n {
        return Err(1620);
    }
    let mut settings = BTreeMap::new();
    for i in 0..n {
        let file = super::target_name(text(ini, 2 * (n + i))?, false);
        if settings.insert(text(ini, 2 * i)?, file).is_some() {
            return Err(1620);
        }
    }
    let mut remaining = 1024 * 1024usize;
    // Components first, then the registry, then directories (Windows
    // Installer SDK, "AppSearch Table"). A value that is found replaces an
    // earlier one, so a property may have several searches.
    let mut order = Vec::with_capacity(rows);
    for i in 0..rows {
        let id = text(table, 2 * (rows + i))?;
        order.push((
            if components.contains_key(id) { 0 } else if locators.contains_key(id) { 1 } else { 2 },
            i,
        ));
    }
    order.sort_unstable();
    for (_, i) in order {
        let prop = text(table, 2 * i)?;
        let id = text(table, 2 * (rows + i))?;
        if !identifier(prop) || !identifier(id) {
            return Err(1620);
        }
        if !prop
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.'))
            || matches!(
                prop,
                "ADDLOCAL" | "REINSTALL" | "REMOVE" | "INSTALLLEVEL" | "ALLUSERS" | "REBOOT"
            )
        {
            result.unsupported += 1;
            continue;
        }
        let found = if let Some(&(component, kind)) = components.get(id) {
            let found = read(COMPONENT, component, if kind == 0x8000 { "folder" } else { "" })?;
            // An installed component whose place is not known
            if found.as_ref().is_some_and(|(_, path)| path.is_empty()) || !matches!(kind, 0 | 0x8000 | 0x8001) {
                result.unsupported += 1;
                continue;
            }
            found
        } else if let Some(name) = signatures.get(id) {
            // A file below a directory, with bounds of its version. Never
            // ignore other bounds such as size or language.
            let tree = (|| {
                let (name, [oldest, newest], _) = (*name)?;
                let &(parent, path, depth) = directories.get(id)?;
                let depth = depth & 0x7fff;
                if !parent.is_empty() || path.is_empty() || depth > 16 || locators.contains_key(id) {
                    return None;
                }
                let base = expand(path, &props)?;
                let rel = base.trim_end_matches('\\').strip_prefix(r"C:\")?;
                (super::safe_leaf(name) && rel.split('\\').all(super::safe_leaf))
                    .then(|| (format!(r"C:\{rel}\"), format!("{depth}|{name}|{oldest}|{newest}")))
            })();
            let file = (|| {
                let (name, ["", ""], true) = (*name)? else { return None };
                let &(parent, path, depth) = directories.get(id)?;
                let &(ancestor, dir, levels) = directories.get(parent)?;
                if !path.is_empty()
                    || !ancestor.is_empty()
                    || !matches!(depth, 0 | 0x8000)
                    || !matches!(levels, 0 | 0x8000 | 0x8001)
                    || signatures.contains_key(parent)
                    || locators.contains_key(id)
                    || locators.contains_key(parent)
                {
                    return None;
                }
                // Resolve only exact, nonrecursive shell-folder parents.
                // These are search locations, never installation destinations.
                let base = match dir {
                    "[DesktopFolder]" if levels != 0x8001 && !props.contains_key("DesktopFolder") =>
                        String::from(super::folders::resolve("DesktopFolder")?),
                    "[StartupFolder]" if levels != 0x8001 && !props.contains_key("StartupFolder") =>
                        format!(r"{}Microsoft\Windows\Start Menu\Programs\Startup", super::folders::resolve("AppDataFolder")?),
                    _ => expand(dir, &props)?.replace(r"\\", r"\"),
                };
                let path = format!(r"{}\{name}", base.trim_end_matches('\\'));
                let rel = path.strip_prefix(r"C:\")?;
                (path.len() < 480 && rel.split('\\').all(super::safe_leaf)).then_some(path)
            })();
            match (tree, file) {
                (Some((base, wanted)), _) => {
                    let found = read(TREE, &base, &wanted)?;
                    if found.is_some() && !matches!(name, Some((_, _, true))) {
                        result.unsupported += 1;
                        continue;
                    }
                    found
                }
                (_, Some(file)) => read(FILE, &file, "")?,
                _ => {
                    result.unsupported += 1;
                    continue;
                }
            }
        } else if let Some(file) = settings.get(id) {
            // Such files are rare today. Without one there is no value.
            let there = match file {
                Some(file) => read(FILE, &format!(r"C:\Windows\{file}"), "")?.is_some(),
                None => true,
            };
            if there {
                result.unsupported += 1;
                continue;
            }
            None
        } else if let Some(&(parent, path, depth)) = directories.get(id) {
            if !parent.is_empty() || !matches!(depth, 0 | 0x8000) || locators.contains_key(id) {
                result.unsupported += 1;
                continue;
            }
            match expand(path, &props) {
                Some(dir)
                    if dir.starts_with(r"C:\")
                        || dir.starts_with(r"c:\")
                        || dir.starts_with(r"%APPDATA%\")
                        || dir.starts_with(r"%LOCALAPPDATA%\") =>
                {
                    read(DIRECTORY, &dir, "")?
                }
                // A sole undefined property expands to no target.
                None if path
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .is_some_and(|k| identifier(k) && !props.contains_key(k)) =>
                {
                    None
                }
                _ => {
                    result.unsupported += 1;
                    continue;
                }
            }
        } else if let Some(&(root, key, name, ty)) = locators.get(id) {
            // AppSearch precedes later type-51 assignments. An absent key
            // property has no target and must never read the hive root.
            if key
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .is_some_and(|k| identifier(k) && !props.contains_key(k))
            {
                result.values.entry(prop.into()).or_insert(None);
                continue;
            }
            let (Some(key), Some(name)) = (expand(key, &props), expand(name, &props)) else {
                result.unsupported += 1;
                continue;
            };
            if root > 3 || key.is_empty() || !matches!(ty, 0 | 1 | 2 | 16 | 17 | 18 | 0x8000) {
                result.unsupported += 1;
                continue;
            }
            let data = read((root | (ty & 16)) as u32, &key, &name)?;
            if matches!(ty, 2 | 18) {
                data
            } else if let Some((kind, bytes)) = data {
                if !matches!(kind, 1 | 2) {
                    result.unsupported += 1;
                    continue;
                }
                let Some(path) = format_value(1, &bytes) else {
                    result.unsupported += 1;
                    continue;
                };
                if path.is_empty() || path.len() >= 480 {
                    result.unsupported += 1;
                    continue;
                }
                let target = if matches!(ty, 0 | 16) {
                    DIRECTORY
                } else {
                    FILE_PARENT
                };
                read(target, &path, "")?
            } else {
                None
            }
        } else {
            result.unsupported += 1;
            continue;
        };
        let value = match found {
            Some((kind, data)) => {
                let Some(v) = format_value(kind, &data) else {
                    result.unsupported += 1;
                    continue;
                };
                remaining = remaining.checked_sub(v.len()).ok_or(1620u32)?;
                Some(v)
            }
            None => None,
        };
        if value.is_some() || !result.values.contains_key(prop) {
            result.values.insert(prop.into(), value);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn property_references() {
        let props = BTreeMap::from([("Lang", "1031"), ("Vers.X", "v4.0"), ("Foo", "[Lang]")]);
        assert_eq!(
            expand("[Vers.X]/[Lang]", &props).as_deref(),
            Some("v4.0/1031")
        );
        assert_eq!(expand("[Foo]", &props).as_deref(), Some("[Lang]"));
        for invalid in ["[Unknown]", "[Lang", "[~]", "[%HOME]", "Lang]"] {
            assert!(expand(invalid, &props).is_none());
        }
    }

    #[test]
    fn typed_registry_properties() {
        assert_eq!(
            format_value(4, &42u32.to_le_bytes()).as_deref(),
            Some("#42")
        );
        assert_eq!(format_value(3, &[0xbc, 0xd]).as_deref(), Some("#xBC0D"));
        assert_eq!(format_value(1, b"#\0a\0\0\0").as_deref(), Some("##a"));
        assert_eq!(format_value(2, b"x\0").as_deref(), Some("#%x"));
        assert!(format_value(1, b"x").is_none());
        assert!(format_value(1, b"x\0\0\0y\0").is_none());
        assert!(format_value(4, b"1").is_none());
    }

    // Tables hold numbers of strings, column after column.
    pub(super) fn table(pool: &mut Vec<&'static str>, rows: &[&[&'static str]]) -> Vec<u8> {
        let mut out = Vec::new();
        for column in 0..rows[0].len() {
            for row in rows {
                let text = row[column];
                let value = match text.strip_prefix('=') {
                    Some(number) => number.parse::<u16>().unwrap() ^ 0x8000,
                    None if text.is_empty() => 0,
                    None => {
                        let at = pool.iter().position(|s| *s == text).unwrap_or_else(|| {
                            pool.push(text);
                            pool.len() - 1
                        });
                        at as u16 + 1
                    }
                };
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        out
    }

    #[test]
    fn several_searches_set_one_property() {
        let mut pool = Vec::new();
        let mut db = Streams::new();
        let rows: &[&[&'static str]] = &[
            &["INSTALLDIR", "Machine"],
            &["INSTALLDIR", "Machine64"],
            &["INSTALLDIR", "User"],
            &["OTHER", "User"],
        ];
        db.insert("!AppSearch".into(), table(&mut pool, rows));
        let rows: &[&[&'static str]] = &[
            &["Machine", "=2", r"Software\Demo", "Path", "=2"],
            &["Machine64", "=2", r"Software\Demo", "Path64", "=2"],
            &["User", "=1", r"Software\Demo", "Path", "=2"],
        ];
        db.insert("!RegLocator".into(), table(&mut pool, rows));
        let rows: &[&[&'static str]] =
            &[&["TARGETDIR", "", "SourceDir"], &["INSTALLDIR", "TARGETDIR", "Demo"]];
        db.insert("!Directory".into(), table(&mut pool, rows));
        let mut index = alloc::vec![0; 4];
        let mut data = Vec::new();
        for text in &pool {
            index.extend_from_slice(&(text.len() as u16).to_le_bytes());
            index.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(text.as_bytes());
        }
        db.insert("!_StringPool".into(), index);
        db.insert("!_StringData".into(), data);
        let run = |known: &[(u32, &str, &str)]| {
            let search = query(&db, &Default::default(), |root, _, name| {
                Ok(known.iter().find(|k| (k.0, k.1) == (root, name)).map(|k| {
                    (1, k.2.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>())
                }))
            })
            .unwrap();
            assert_eq!(search.unsupported, 0);
            let names = strings(&db).unwrap();
            let found = super::super::folders::found(&db, &names, &search.values).unwrap();
            (search.values["INSTALLDIR"].clone(), found.len())
        };
        // Nothing there, one of them there, and a later result replaces an earlier one.
        assert_eq!(run(&[]), (None, 0));
        assert_eq!(run(&[(2, "Path", r"C:\Old\")]), (Some(r"C:\Old\".into()), 1));
        assert_eq!(
            run(&[(2, "Path", r"C:\Old\"), (1, "Path", r"C:\Mine\")]),
            (Some(r"C:\Mine\".into()), 1)
        );
        // What cannot be a place for files on drive C is no destination.
        for bad in [r"D:\Old\", r"C:\", r"C:\..\Old"] {
            assert_eq!(run(&[(2, "Path64", bad)]), (Some(bad.into()), 0));
        }
    }

    #[test]
    #[ignore = "WXE_TEST_SEARCH_MSI from build-msi-conditional.sh --appsearch"]
    fn search_costs_both_views() {
        let data = std::fs::read(std::env::var("WXE_TEST_SEARCH_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode(&data).unwrap();
        let mut options = super::super::options::Options::parse("ADDLOCAL=ALL").unwrap();
        assert!(super::super::plan(&db, &options).is_none());
        let search = query(&db, &options, |root, path, name| {
            let string = |s: &str| {
                Ok(Some((
                    1,
                    s.encode_utf16()
                        .flat_map(u16::to_le_bytes)
                        .collect::<Vec<_>>(),
                )))
            };
            if root == DIRECTORY {
                return if path == r"C:\Windows\" {
                    string(path)
                } else {
                    Ok(None)
                };
            }
            if root == FILE {
                assert_eq!(path, r"C:\Windows\System32\kernel32.dll");
                return string(path);
            }
            if root == FILE_PARENT {
                assert_eq!(path, r"C:\multi.msi");
                return string(r"C:\");
            }
            if name == "FilePath" {
                assert_eq!(root, 2);
                return string(r"C:\multi.msi");
            }
            assert_eq!(path, r"SOFTWARE\anyOSMsiSearch");
            if name == "Missing" {
                return Ok(None);
            }
            assert_eq!(name, "Value");
            let n = match root {
                2 => 32u32,
                18 => 64u32,
                _ => panic!(),
            };
            Ok(Some((4, n.to_le_bytes().to_vec())))
        })
        .unwrap();
        assert_eq!(search.values.len(), 8);
        assert_eq!(search.values["UNBOUND"], None);
        assert_eq!(
            search.values["SYSTEMFILE"].as_deref(),
            Some(r"C:\Windows\System32\kernel32.dll")
        );
        assert_eq!(search.unsupported, 0);
        options.search = Some(search);
        let pkg = super::super::plan(&db, &options).unwrap();
        assert!(pkg.files.iter().any(|(file, _)| file == "hello.txt"));
        options
            .search
            .as_mut()
            .unwrap()
            .values
            .insert("VIEW64".into(), None);
        let pkg = super::super::plan(&db, &options).unwrap();
        assert!(!pkg.files.iter().any(|(file, _)| file == "hello.txt"));
    }

    #[test]
    #[ignore = "WXE_TEST_CAB_MSI points at a real package"]
    fn count_registry_lookups() {
        let data = std::fs::read(std::env::var("WXE_TEST_CAB_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode(&data).unwrap();
        let mut views = [0; 3];
        let search = query(
            &db,
            &super::super::options::Options::default(),
            |root, _, _| {
                views[(root >> 4) as usize] += 1;
                Ok(None)
            },
        )
        .unwrap();
        println!(
            "RegLocator: {} WOW32, {} WOW64, {} paths, {} unsupported",
            views[0], views[1], views[2], search.unsupported
        );
        assert_eq!(
            search.values.len() + search.unsupported,
            db.get("!AppSearch").map_or(0, |v| v.len() / 4)
        );
    }
}


#[cfg(test)]
#[path = "appsearch/shortcut_tests.rs"]
mod shortcut_tests;
