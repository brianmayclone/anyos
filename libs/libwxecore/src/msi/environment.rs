//! The Environment table. A variable is a value in the registry. An entry of
//! a list, such as a directory in the search path, is added to and taken out
//! of the present value; see msi_list_value.h for that side.
use super::{registry::{expand, Value}, sequence::identifier, word, ComponentPaths, Streams};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, vec::Vec};

/// Kinds of a change that concerns one entry of a list with semicolons.
pub(super) const APPEND: u32 = 0x102;
pub(super) const PREPEND: u32 = 0x202;
const MACHINE: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";

/// Whether the present value satisfies a planned one.
pub(super) fn holds(value: &Value, kind: u32, data: &[u8]) -> bool {
    if !matches!(value.kind, APPEND | PREPEND) {
        return value.kind == kind && value.data == data;
    }
    let units = |b: &[u8]| -> Vec<u16> {
        b.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).take_while(|&c| c != 0).collect()
    };
    let text = |b: &[u8]| String::from_utf16_lossy(&units(b));
    let (list, entry) = (text(data), text(&value.data));
    matches!(kind, 1 | 2) && list.split(';').any(|part| part.eq_ignore_ascii_case(&entry))
}

/// Only rows that a removal undoes are accepted. A row without "-" would
/// leave its value behind, which the receipt cannot describe.
pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    paths: &ComponentPaths,
    names: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
    files: &BTreeMap<&str, String>,
    values: &mut Vec<Value>,
) -> Option<()> {
    let Some(table) = db.get("!Environment") else { return Some(()) };
    let n = table.len() / 8;
    if n > 1024 || table.len() != 8 * n {
        return None;
    }
    let text = |column: usize, r: usize| pool.get(word(table, 2 * (column * n + r))?).copied();
    let mut ids = BTreeSet::new();
    for r in 0..n {
        let (id, name, value, component) = (text(0, r)?, text(1, r)?, text(2, r)?, text(3, r)?);
        let (_, _, active, _) = paths.get(component)?;
        if !identifier(id) || !ids.insert(id) {
            return None;
        }
        if !active {
            continue;
        }
        let plain = name.trim_start_matches(['=', '+', '-', '*']);
        let marks = &name[..name.len() - plain.len()];
        if !marks.contains('-') || marks.contains('+') || !identifier(plain) || plain.len() > 56 {
            return None;
        }
        let (kind, value) = if let Some(entry) = value.strip_prefix("[~];") {
            (APPEND, entry)
        } else if let Some(entry) = value.strip_suffix(";[~]") {
            (PREPEND, entry)
        } else {
            (if value.contains('%') { 2 } else { 1 }, value)
        };
        let text = expand(value, files, names, components)?;
        let list = matches!(kind, APPEND | PREPEND);
        if text.is_empty() || text.contains('\0') || text.len() >= if list { 400 } else { 4096 } || (list && text.contains(';')) {
            return None;
        }
        let (root, key) = if marks.contains('*') { (2 | 16, MACHINE) } else { (1, "Environment") };
        if values.iter().any(|v| {
            v.root == root && v.key.eq_ignore_ascii_case(key) && v.name.eq_ignore_ascii_case(plain)
        }) {
            return None;
        }
        values.push(Value {
            root,
            key: key.into(),
            name: plain.into(),
            kind,
            data: text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
        });
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn rows(name: &str, value: &str) -> Option<Vec<Value>> {
        let pool = ["", "Id", name, value, "C"];
        let table = [1u16, 2, 3, 4].iter().flat_map(|v| v.to_le_bytes()).collect();
        let db = Streams::from([("!Environment".into(), table)]);
        let paths = BTreeMap::from([("C", (String::new(), "", true, 0))]);
        let names = BTreeMap::from([("DIR", String::from(r"C:\Tools\"))]);
        let mut values = vec![];
        plan(&db, &pool, &paths, &names, &BTreeMap::new(), &BTreeMap::new(), &mut values)?;
        Some(values)
    }

    #[test]
    fn entries_of_the_search_path() {
        let values = rows("=-*PATH", "[~];[DIR]").unwrap();
        let v = &values[0];
        assert_eq!((v.root, v.key.as_str(), v.name.as_str(), v.kind), (18, MACHINE, "PATH", APPEND));
        let wide = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert_eq!(v.data, wide(r"C:\Tools\"));
        assert!(holds(v, 2, &wide(r"C:\Windows;c:\tools\")));
        assert!(!holds(v, 2, &wide(r"C:\Windows;C:\Tools\x")));
        assert_eq!(rows("-Path", "[DIR];[~]").unwrap()[0].kind, PREPEND);
        let own = &rows("=-HOME_DIR", "[DIR]x").unwrap()[0];
        assert_eq!((own.root, own.key.as_str(), own.kind), (1, "Environment", 1));
        for (name, value) in [("PATH", "[~];[DIR]"), ("!-*PATH", "[DIR]"), ("+-X", "1"), ("-X", ""),
                              ("-X", "[~];a;b"), ("-X", "a;[~];b"), ("-", "a")] {
            assert!(rows(name, value).is_none(), "{name} {value}");
        }
    }
}
