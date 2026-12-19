//! Prepare Registry rows before changing files. Each operation describes
//! one typed value. Key-tree deletion and multi-string mutation are not
//! part of this transaction.
mod com;
use super::{sequence::identifier, word, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

#[derive(Debug)]
pub(super) struct Value {
    pub root: u32,
    pub key: String,
    pub name: String,
    pub kind: u32,
    pub data: Vec<u8>,
}

fn encode(text: &str, files: &BTreeMap<&str, String>) -> Option<(u32, Vec<u8>)> {
    if text.contains('\0') || text.len() > 8192 {
        return None;
    }
    if let Some(hex) = text.strip_prefix("#x") {
        if hex.len() % 2 != 0 || !hex.is_ascii() {
            return None;
        }
        let data = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|p| u8::from_str_radix(core::str::from_utf8(p).ok()?, 16).ok())
            .collect::<Option<Vec<_>>>()?;
        return Some((3, data));
    }
    let (kind, mut rest) = if let Some(s) = text.strip_prefix("#%") {
        (2, s)
    } else if text.starts_with("##") {
        (1, &text[1..])
    } else if let Some(num) = text.strip_prefix('#') {
        let n = num
            .parse::<u32>()
            .ok()
            .or_else(|| num.parse::<i32>().ok().map(|n| n as u32))?;
        return Some((4, n.to_le_bytes().to_vec()));
    } else {
        (1, text)
    };
    let mut expanded = String::new();
    while let Some((literal, next)) = rest.split_once('[') {
        let (file, tail) = next.strip_prefix('#')?.split_once(']')?;
        if literal.contains(']') || !identifier(file) {
            return None;
        }
        expanded.push_str(literal);
        expanded.push_str(files.get(file)?);
        if expanded.len() > 8192 {
            return None;
        }
        rest = tail;
    }
    if rest.contains(']') {
        return None;
    }
    expanded.push_str(rest);
    let bytes = expanded
        .encode_utf16()
        .chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    (bytes.len() <= 8192).then_some((kind, bytes))
}

pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    all_users: Option<&str>,
    active: impl Fn(&str) -> Option<bool>,
    files: &BTreeMap<&str, String>,
    features: &BTreeMap<&str, bool>,
) -> Option<Vec<Value>> {
    let table = db.get("!Registry").map(Vec::as_slice).unwrap_or_default();
    let n = table.len() / 12;
    if n > 16384 || table.len() != 12 * n {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut destinations = BTreeSet::new();
    let mut values = Vec::new();
    let mut remaining = 16usize * 1024 * 1024;
    for r in 0..n {
        let entry = |col: usize| word(table, 2 * (col * n + r));
        let text = |col: usize| pool.get(entry(col)?).copied();
        let id = text(0)?;
        if !identifier(id) || !ids.insert(id) {
            return None;
        }
        if !active(text(5)?)? {
            continue;
        }
        let mut root = (entry(1)? ^ 0x8000) as i16;
        let mut key = String::from(text(2)?);
        let name = text(3)?;
        if root == -1 || root == 0 {
            if root == 0 {
                key = format!("Software\\Classes\\{key}");
            }
            root = match all_users {
                None | Some("") => 1,
                Some("1") => 2,
                _ => return None,
            };
        }
        // All executable file components currently target Program Files (x86).
        // HKCU is shared between views. Other roots use the 32-bit view.
        if !(1..=3).contains(&root)
            || key.is_empty()
            || key.len() >= 480
            || name.len() >= 480
            || !key.is_ascii()
            || !name.is_ascii()
            || key.contains(['[', ']', '\0'])
            || name.contains(['[', ']', '\0'])
            || key
                .split('\\')
                .any(|p| p.is_empty() || matches!(p, "." | ".."))
            || entry(4)? == 0
            || !destinations.insert((root, key.to_ascii_uppercase(), name.to_ascii_uppercase()))
        {
            return None;
        }
        let (kind, data) = encode(text(4)?, files)?;
        remaining = remaining.checked_sub(key.len() + name.len() + data.len())?;
        values.push(Value {
            root: root as u32,
            key,
            name: name.into(),
            kind,
            data,
        });
    }
    com::plan(db, pool, all_users, &active, files, features, &mut values)?;
    Some(values)
}

// The caller checks every destination immediately before updating it.
// An inverse operation also compares its expected bytes, never replacing
// an unrelated value that another application has changed.
pub(super) fn apply(
    values: &[Value],
    remove: bool,
    mut update: impl FnMut(&Value, bool) -> bool,
) -> bool {
    for (i, value) in values.iter().enumerate() {
        if !update(value, remove) {
            for rollback in values[..i].iter().rev() {
                update(rollback, !remove);
            }
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_values_and_file_references() {
        let files = BTreeMap::from([("Exe", String::from(r"C:\Example\Demo.exe"))]);
        assert_eq!(encode("#-1", &files).unwrap(), (4, vec![255; 4]));
        assert_eq!(encode("#x0012AF", &files).unwrap(), (3, vec![0, 18, 175]));
        assert_eq!(encode("##A", &files).unwrap(), (1, b"#\0A\0\0\0".to_vec()));
        assert_eq!(encode("#%[#Exe]", &files).unwrap().0, 2);
        for bad in [
            "#x1",
            "#xZZ",
            "[~]",
            "[#Unknown]",
            "[!Exe]",
            "[PATH]",
            "a\0b",
        ] {
            assert!(encode(bad, &files).is_none());
        }
    }
    #[test]
    fn undo_in_reverse_order() {
        let values = (0..4)
            .map(|v| Value {
                root: 1,
                key: "T".into(),
                name: format!("V{v}"),
                kind: 4,
                data: vec![v],
            })
            .collect::<Vec<_>>();
        let mut recorded = Vec::new();
        assert!(!apply(&values, false, |v, remove| {
            recorded.push((v.data[0], remove));
            v.data[0] != 2
        }));
        assert_eq!(
            recorded,
            [(0, false), (1, false), (2, false), (1, true), (0, true)]
        );
    }

    #[test]
    #[ignore = "WXE_TEST_CAB_MSI points at a real package"]
    fn count_registry_data() {
        let data = std::fs::read(std::env::var("WXE_TEST_CAB_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode(&data).unwrap();
        let pool = super::super::strings(&db).unwrap();
        let table = db.get("!Registry").map(Vec::as_slice).unwrap_or_default();
        let n = table.len() / 12;
        assert_eq!(n * 12, table.len());
        let mut count = [0; 5];
        for i in 0..n {
            let index = word(table, 2 * (4 * n + i)).unwrap();
            if index != 0 {
                if let Some((kind, _)) = encode(pool[index], &BTreeMap::new()) {
                    count[kind as usize] += 1;
                    continue;
                }
            }
            count[0] += 1;
        }
        println!(
            "Registry: {} total, {} strings, {} expanded, {} binary, {} DWORDs, {} unresolved",
            n, count[1], count[2], count[3], count[4], count[0]
        );
    }

    #[test]
    #[ignore = "WXE_TEST_REG_MSI from build-msi-conditional.sh --registry"]
    fn registry_plan() {
        let input = std::fs::read(std::env::var("WXE_TEST_REG_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode(&input).unwrap();
        let mut options = super::super::options::Options::default();
        assert!(super::super::plan(&db, &options).is_none());
        options.registry = true;
        let package = super::super::plan(&db, &options).unwrap();
        assert_eq!(package.registry.len(), 3);
        assert!(package
            .registry
            .iter()
            .any(|r| r.name == "Main" && r.kind == 3 && r.data == [0xfe, 9]));
        options.values.insert("ADDLOCAL".into(), "Extra".into());
        let package = super::super::plan(&db, &options).unwrap();
        assert_eq!(package.registry.len(), 2);
        assert!(!package.registry.iter().any(|r| r.name == "Main"));
    }
}
