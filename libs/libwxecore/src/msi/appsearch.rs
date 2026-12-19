//! Read-only AppSearch/RegLocator costing for bounded registry value names.
//! The caller supplies the registry implementation and its security context.
use super::{sequence::identifier, strings, word, Streams};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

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
    let mut remaining = 1024 * 1024usize;
    for i in 0..rows {
        let prop = text(table, 2 * i)?;
        let id = text(table, 2 * (rows + i))?;
        if !identifier(prop) || !identifier(id) {
            return Err(1620);
        }
        let Some(&(root, key, name, ty)) = locators.get(id) else {
            result.unsupported += 1;
            continue;
        };
        let (Some(key), Some(name)) = (expand(key, &props), expand(name, &props)) else {
            result.unsupported += 1;
            continue;
        };
        if root > 3
            || !matches!(ty, 2 | 18)
            || key.is_empty()
            || !prop
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.'))
            || matches!(
                prop,
                "ADDLOCAL" | "REINSTALL" | "REMOVE" | "INSTALLLEVEL" | "ALLUSERS" | "REBOOT"
            )
            || result.values.contains_key(prop)
        {
            result.unsupported += 1;
            continue;
        }
        let value = match read((root | (ty & 16)) as u32, &key, &name)? {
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
        result.values.insert(prop.into(), value);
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

    #[test]
    #[ignore = "WXE_TEST_SEARCH_MSI from build-msi-conditional.sh --appsearch"]
    fn search_costs_both_views() {
        let data = std::fs::read(std::env::var("WXE_TEST_SEARCH_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode(&data).unwrap();
        let mut options = super::super::options::Options::parse("ADDLOCAL=ALL").unwrap();
        assert!(super::super::plan(&db, &options).is_none());
        let search = query(&db, &options, |root, path, name| {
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
        assert_eq!(search.values.len(), 3);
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
        let mut views = [0; 2];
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
            "RegLocator: {} WOW32, {} WOW64, {} unsupported",
            views[0], views[1], search.unsupported
        );
        assert_eq!(
            search.values.len() + search.unsupported,
            db.get("!AppSearch").map_or(0, |v| v.len() / 4)
        );
    }
}
