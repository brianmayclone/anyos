//! The table RemoveRegistry: keys and values that an installation removes, for
//! example those of an older version. A later removal has nothing to undo.
use super::{registry::expand, sequence::identifier, word, ComponentPaths, Streams, WIN64};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

#[derive(Debug, PartialEq)]
pub(super) struct Obsolete {
    pub root: u32,
    pub key: String,
    /// None for the key with everything below.
    pub name: Option<String>,
}

/// Keys that belong to everyone. A package can only mean something below.
fn shared(root: u32, key: &str) -> bool {
    let parts: Vec<String> = key.split('\\').map(str::to_ascii_uppercase).collect();
    // The name of the 32-bit view stands for the keys that it shows. Below
    // HKEY_USERS the account comes first.
    let parts: Vec<&str> = parts.iter().map(String::as_str)
        .skip(usize::from(root == 3)).filter(|part| *part != "WOW6432NODE").collect();
    match parts[..] {
        [] | [_] => true,
        ["SYSTEM" | "HARDWARE" | "SAM" | "SECURITY", ..] => true,
        ["SOFTWARE", second] => matches!(second, "CLASSES" | "MICROSOFT" | "POLICIES"),
        ["SOFTWARE", "CLASSES", third] => {
            matches!(third, "CLSID" | "INTERFACE" | "TYPELIB" | "APPID" | "MIME" | "APPLICATIONS" | "*" | "DIRECTORY" | "FOLDER")
        }
        ["SOFTWARE", "MICROSOFT", _] | ["SOFTWARE", "MICROSOFT", "WINDOWS" | "WINDOWS NT", _] => true,
        ["SOFTWARE", "MICROSOFT", "WINDOWS" | "WINDOWS NT", "CURRENTVERSION", _] => true,
        _ => false,
    }
}

pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    all_users: Option<&str>,
    paths: &ComponentPaths,
    names: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
    files: &BTreeMap<&str, String>,
) -> Option<Vec<Obsolete>> {
    let rows = db.get("!RemoveRegistry").map_or(&[][..], |t| &t[..]);
    let n = rows.len() / 10;
    if n > 4096 || rows.len() != n * 10 {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut result = Vec::new();
    for r in 0..n {
        let raw = |column: usize| word(rows, 2 * (column * n + r));
        let text = |column: usize| pool.get(raw(column)?).copied();
        let id = text(0)?;
        if !identifier(id) || !ids.insert(id) {
            return None;
        }
        let (_, _, active, flags) = paths.get(text(4)?)?;
        if !active {
            continue;
        }
        let mut key = expand(text(2)?, files, names, components)?;
        let name = expand(text(3)?, files, names, components)?;
        // The place of an older version that is not there.
        if key.is_empty() {
            continue;
        }
        let machine = match all_users {
            None | Some("") => 1,
            Some("1") => 2,
            _ => return None,
        };
        let root = match (raw(1)? ^ 0x8000) as i16 {
            -1 => machine,
            0 => {
                key = format!("Software\\Classes\\{key}");
                machine
            }
            root @ 1..=3 => root as u32,
            _ => return None,
        };
        let whole = name == "-";
        if key.len() >= 480
            || name.len() >= 480
            || !key.is_ascii()
            || !name.is_ascii()
            || key.contains(['[', ']', '\0'])
            || name.contains(['[', ']', '\0'])
            || key.split('\\').any(|p| p.is_empty() || matches!(p, "." | ".."))
            || (whole && shared(root, &key))
        {
            return None;
        }
        let root = if root != 1 && flags & WIN64 != 0 { root | 16 } else { root };
        result.push(Obsolete { root, key, name: (!whole).then_some(name) });
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::super::sample::database;
    use super::*;

    fn run(root: &str, key: &str, name: &str, active: bool) -> Option<Vec<Obsolete>> {
        let db = database(&[("RemoveRegistry", &[&["row"], &[root], &[key], &[name], &["Main"]])]);
        let pool = super::super::strings(&db)?;
        let paths = [("Main", (String::from("Demo"), "exe", active, 0))].into_iter().collect();
        let names = BTreeMap::from([("Old", String::new())]);
        plan(&db, &pool, Some("1"), &paths, &names, &BTreeMap::new(), &BTreeMap::new())
    }

    #[test]
    fn old_keys_and_values() {
        let row = |key: &str, name: Option<&str>| {
            Some(alloc::vec![Obsolete { root: 2, key: key.into(), name: name.map(String::from) }])
        };
        assert_eq!(run("#0", "Demo.1", "-", true), row(r"Software\Classes\Demo.1", None));
        assert_eq!(run("#2", r"Software\Demo", "Name", true), row(r"Software\Demo", Some("Name")));
        assert_eq!(run("#2", r"Software\Demo", "", true), row(r"Software\Demo", Some("")));
        assert_eq!(run("#0", "Demo.1", "-", false), Some(Vec::new()));
        assert_eq!(run("#2", "[Old]", "-", true), Some(Vec::new()));
    }

    #[test]
    fn keys_of_everyone_stay() {
        for key in [
            "Software",
            r"Software\Wow6432Node",
            r"Software\Wow6432Node\Microsoft",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            r"Software\Classes\Wow6432Node",
            r"Software\Classes\Wow6432Node\CLSID",
            r"Software\Wow6432Node\Classes\CLSID",
            r"Software\Microsoft",
            r"SOFTWARE\Microsoft\Windows",
            r"Software\Microsoft\Windows\CurrentVersion",
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"Software\Classes\CLSID",
            r"SYSTEM\CurrentControlSet\Services\Tcpip",
            r"Software\\Demo",
            r"Software\..\Demo",
        ] {
            assert_eq!(run("#2", key, "-", true), None, "{key}");
        }
        assert!(run("#0", "CLSID", "-", true).is_none());
        assert!(run("#0", r"Wow6432Node\CLSID", "-", true).is_none());
        assert!(run("#3", r".DEFAULT\Software\Microsoft", "-", true).is_none());
        assert!(run("#2", r"Software\Wow6432Node\Demo", "-", true).is_some());
        assert!(run("#0", r"Wow6432Node\CLSID\{8E9FA0B1-1122-4334-9556-778899AABBCC}", "-", true).is_some());
        assert!(run("#3", r".DEFAULT\Software\Demo", "-", true).is_some());
        assert!(run("#2", r"Software\Microsoft\Windows\CurrentVersion\App Paths\DEMO.EXE", "-", true).is_some());
    }
}
