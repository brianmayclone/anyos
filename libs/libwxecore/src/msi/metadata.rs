//! Validate already-merged module provenance and opaque icon resources.
//! These rows do not select components, authorize DLLs, or schedule actions.
//! Registry, assembly, SelfReg and shortcut work remains with its own planner.
use super::{sequence::identifier, word, Streams};
use alloc::{collections::BTreeSet, format};

fn rows(data: &[u8], width: usize, limit: usize) -> Option<usize> {
    let n = data.len() / width;
    (n <= limit && n * width == data.len()).then_some(n)
}

// Column-major tables: an extra or retyped column would reinterpret every row.
pub(super) fn schema(db: &Streams, pool: &[&str], name: &str, fields: &[(&str, usize)]) -> Option<()> {
    let cols = db.get("!_Columns")?;
    let n = rows(cols, 8, 65535)?;
    let mut seen = 0;
    for i in 0..n {
        if *pool.get(word(cols, 2 * i)?)? != name {
            continue;
        }
        let col = (word(cols, 2 * (n + i))? ^ 0x8000).checked_sub(1)?;
        let &(field, kind) = fields.get(col)?;
        let found = word(cols, 2 * (3 * n + i))? ^ 0x8000;
        // The low byte of a text column is only its longest permitted value.
        let text = kind & 0x800 != 0 && kind & 0xff != 0 && found & 0xff != 0;
        let mask = if text { !0xff } else { !0 };
        if seen & (1 << col) != 0
            || *pool.get(word(cols, 2 * (2 * n + i))?)? != field
            || found & mask != kind & mask
        {
            return None;
        }
        seen |= 1 << col;
    }
    (seen == (1 << fields.len()) - 1).then_some(())
}

fn key(name: &str) -> bool {
    name.len() <= 72
        && identifier(name)
        && !name.as_bytes()[0].is_ascii_digit()
        && !name.starts_with('.')
}

fn module_id(name: &str) -> bool {
    let Some((prefix, suffix)) = name.rsplit_once('.') else {
        return false;
    };
    key(name)
        && !prefix.is_empty()
        && suffix.len() == 36
        && suffix.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'_'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

// Merging appends a dot and the module GUID to a component key. Only
// discount that suffix when it belongs to this link's declared module.
fn component_key(name: &str, module: &str) -> bool {
    if name.len() <= 72 {
        return key(name);
    }
    let Some((prefix, suffix)) = name.rsplit_once('.') else {
        return false;
    };
    key(prefix) && module_id(module) && module.rsplit_once('.').map(|(_, id)| id) == Some(suffix)
}

#[cfg(test)]
mod link_tests;

fn version(text: &str) -> bool {
    let mut parts = text.split('.');
    parts
        .by_ref()
        .take(4)
        .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) && p.parse::<u16>().is_ok())
        && parts.next().is_none()
}

fn modules(db: &Streams, pool: &[&str], signatures: &[u8], links: &[u8]) -> Option<()> {
    schema(
        db,
        pool,
        "ModuleSignature",
        &[
            ("ModuleID", 0x2d48),
            ("Language", 0x2502),
            ("Version", 0x0d48),
        ],
    )?;
    schema(
        db,
        pool,
        "ModuleComponents",
        &[
            ("Component", 0x2d48),
            ("ModuleID", 0x2d48),
            ("Language", 0x2502),
        ],
    )?;
    let text = |b: &[u8], index| pool.get(word(b, 2 * index)?).copied();
    let mut declared = BTreeSet::new();
    let n = rows(signatures, 6, super::MAX_ROWS)?;
    for i in 0..n {
        let id = text(signatures, i)?;
        let lang = word(signatures, 2 * (n + i))? ^ 0x8000;
        if !module_id(id)
            || lang > 32767
            || !version(text(signatures, 2 * n + i)?)
            || !declared.insert((id, lang))
        {
            return None;
        }
    }
    let table = db.get("!Component")?;
    let mut components = BTreeSet::new();
    for i in 0..rows(table, 12, super::MAX_ROWS)? {
        if !components.insert(text(table, i)?) {
            return None;
        }
    }
    let n = rows(links, 6, super::MAX_ROWS)?;
    for i in 0..n {
        let component = text(links, i)?;
        let id = text(links, n + i)?;
        let lang = word(links, 2 * (2 * n + i))? ^ 0x8000;
        if !declared.contains(&(id, lang))
            || !component_key(component, id)
            || !components.remove(component)
        {
            return None;
        }
    }
    // A module may bring actions or properties only.
    Some(())
}

fn icons(db: &Streams, pool: &[&str], table: &[u8]) -> Option<()> {
    schema(db, pool, "Icon", &[("Name", 0x2d48), ("Data", 0x0900)])?;
    let mut names = BTreeSet::new();
    let n = rows(table, 4, 512)?;
    for i in 0..n {
        let name = *pool.get(word(table, 2 * i)?)?;
        // Only icons of shortcuts need the extension of their target.
        let ext = name.rsplit_once('.').map_or("ico", |(_, ext)| ext);
        // Data is an object marker, not a string-pool index. Metadata
        // decoding retains the presence of validated nonempty streams.
        if !key(name)
            || !["ico", "exe", "dll"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
            || word(table, 2 * (n + i))? != 1
            || !names.insert(name)
            || db.get(&format!("Icon.{name}"))?.is_empty()
        {
            return None;
        }
    }
    let props = db.get("!Property")?;
    let n = rows(props, 4, 65535)?;
    let mut found = false;
    for i in 0..n {
        if *pool.get(word(props, 2 * i)?)? == "ARPPRODUCTICON" {
            if found || !names.contains(pool.get(word(props, 2 * (n + i))?)?) {
                return None;
            }
            found = true;
        }
    }
    Some(())
}

// A merged product may retain the module's original sequence numbers.
// Only the product sequence runs. Require an unambiguous counterpart for
// each standard action and preserve their relative order across renumbering.
fn module_sequence(db: &Streams, pool: &[&str], module: &str, product: &str) -> Option<()> {
    let source = db.get(&format!("!{module}"))?;
    let target = db.get(&format!("!{product}"))?;
    schema(db, pool, module, &[
        ("Action", 0x2d40), ("Sequence", 0x1502), ("BaseAction", 0x1d40),
        ("After", 0x1502), ("Condition", 0x1dff),
    ])?;
    schema(db, pool, product, &[
        ("Action", 0x2d48), ("Condition", 0x1dff), ("Sequence", 0x1502),
    ])?;
    let n = rows(source, 10, 3)?;
    if n == 0 { return None; }
    let m = rows(target, 6, 4096)?;
    let mut positions = alloc::vec::Vec::new();
    for i in 0..n {
        let name = *pool.get(word(source, 2 * i)?)?;
        let order = word(source, 2 * (n + i))?;
        if !(name == "AppSearch" || (product == "InstallExecuteSequence"
            && matches!(name, "RemoveFiles" | "InstallFiles")))
            || order <= 0x8000
            || word(source, 2 * (2 * n + i))? != 0
            || word(source, 2 * (3 * n + i))? != 0
            || word(source, 2 * (4 * n + i))? != 0
        {
            return None;
        }
        if let Some(actions) = db.get("!CustomAction").filter(|v| !v.is_empty()) {
            for j in 0..rows(actions, super::action_width(db, pool)?, super::MAX_ROWS)? {
                if *pool.get(word(actions, 2 * j)?)? == name {
                    return None;
                }
            }
        }
        let mut found = None;
        for j in 0..m {
            if *pool.get(word(target, 2 * j)?)? == name {
                if found.is_some() || word(target, 2 * (m + j))? != 0 {
                    return None;
                }
                found = Some(word(target, 2 * (2 * m + j))?);
            }
        }
        let actual = found?;
        let mut count = 0;
        for j in 0..m {
            if word(target, 2 * (2 * m + j))? == actual {
                count += 1;
            }
        }
        if actual <= 0x8000 || count != 1 || positions.iter().any(|&(a, b)| {
            a == order || b == actual || (a < order) != (b < actual)
        }) {
            return None;
        }
        positions.push((order, actual));
    }
    Some(())
}

#[cfg(test)]
mod sequence_tests;

pub(super) fn validate(db: &Streams, pool: &[&str]) -> Option<()> {
    let data = |name: &str| db.get(name).map_or(&[][..], |v| v.as_slice());
    let signatures = data("!ModuleSignature");
    let links = data("!ModuleComponents");
    if !signatures.is_empty() || !links.is_empty() {
        modules(db, pool, signatures, links)?;
    }
    for (module, product) in [
        ("ModuleInstallExecuteSequence", "InstallExecuteSequence"),
        ("ModuleInstallUISequence", "InstallUISequence"),
    ] {
        if !data(&format!("!{module}")).is_empty() {
            if signatures.is_empty() {
                return None;
            }
            module_sequence(db, pool, module, product)?;
        }
    }
    let table = data("!Icon");
    if !table.is_empty() {
        icons(db, pool, table)?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn words(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    #[test]
    fn merged_components_and_icon_must_resolve() {
        let pool = [
            "",
            "ModuleSignature",
            "ModuleComponents",
            "Icon",
            "ModuleID",
            "Language",
            "Version",
            "Component",
            "Name",
            "Data",
            "Sample.11111111_2222_3333_4444_555555555555",
            "1.2.3.4",
            "Example",
            "App.exe",
            "ARPPRODUCTICON",
            "Missing",
            "65536.0",
        ];
        let mut db = Streams::new();
        assert_eq!(validate(&db, &pool), Some(()));
        db.insert(
            "!_Columns".into(),
            words(&[
                1, 1, 1, 2, 2, 2, 3, 3, 0x8001, 0x8002, 0x8003, 0x8001, 0x8002, 0x8003, 0x8001,
                0x8002, 4, 5, 6, 7, 4, 5, 8, 9, 0xad48, 0xa502, 0x8d48, 0xad48, 0xad48, 0xa502,
                0xad48, 0x8900,
            ]),
        );
        db.insert("!ModuleSignature".into(), words(&[10, 0x8409, 11]));
        db.insert("!ModuleComponents".into(), words(&[12, 10, 0x8409]));
        db.insert("!Component".into(), words(&[12, 0, 0, 0, 0, 0]));
        db.insert("!Icon".into(), words(&[13, 1]));
        db.insert("Icon.App.exe".into(), vec![1]);
        db.insert("!Property".into(), words(&[14, 13]));
        assert_eq!(validate(&db, &pool), Some(()));
        // A module may consist of actions or properties, and declare shorter texts.
        let mut other = db.clone();
        other.insert("!ModuleComponents".into(), vec![]);
        assert_eq!(validate(&other, &pool), Some(()));
        let version = other["!_Columns"].len() / 8 * 6 + 4;
        other.get_mut("!_Columns").unwrap()[version] = 0x20;
        assert_eq!(validate(&other, &pool), Some(()));
        for (table, data) in [
            ("!ModuleSignature", words(&[10, 0x8409, 16])),
            ("!ModuleSignature", words(&[10, 10, 0x8409, 0x8409, 11, 11])),
            ("!ModuleSignature", vec![]),
            ("!ModuleComponents", words(&[12, 10, 0x8407])),
            ("!ModuleComponents", words(&[15, 10, 0x8409])),
            (
                "!ModuleComponents",
                words(&[12, 12, 10, 10, 0x8409, 0x8409]),
            ),
            ("!Icon", words(&[13, 13, 1, 1])),
            ("!Icon", words(&[13, 0])),
            ("!Icon", vec![13]),
            ("Icon.App.exe", vec![]),
            ("!Property", words(&[14, 15])),
            ("!_Columns", vec![]),
        ] {
            let mut bad = db.clone();
            bad.insert(table.into(), data);
            assert!(validate(&bad, &pool).is_none(), "{table}");
        }
    }

    #[test]
    #[ignore = "WXE_STREAM_MSI must be the trial MSI with a merged module"]
    fn trial_metadata() {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode_metadata(
            file.metadata().unwrap().len() as usize,
            |offset, buf| {
                file.seek(SeekFrom::Start(offset as u64)).ok()?;
                file.read_exact(buf).ok()
            },
        )
        .unwrap();
        let pool = super::super::strings(&db).unwrap();
        assert_eq!(db["!ModuleSignature"].len(), 6);
        assert_eq!(db["!ModuleComponents"].len(), 30);
        assert_eq!(db["!Icon"].len(), 4);
        assert_eq!(validate(&db, &pool), Some(()));
    }
}
