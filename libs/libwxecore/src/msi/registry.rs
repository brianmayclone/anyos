//! Prepare Registry rows before changing files. Each operation describes
//! one typed value. Key-tree deletion and multi-string mutation are not
//! part of this transaction.
mod com;
mod extension;
use super::{sequence::identifier, word, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

/// Limits the receipt, which stores the added rows.
pub(super) const MAX_ROWS: usize = 64;

#[derive(Debug)]
pub(super) struct Value {
    pub root: u32,
    pub key: String,
    pub name: String,
    pub kind: u32,
    pub data: Vec<u8>,
}

impl Value {
    pub(super) fn same_place(&self, other: &Value) -> bool {
        self.root == other.root
            && self.key.eq_ignore_ascii_case(&other.key)
            && self.name.eq_ignore_ascii_case(&other.name)
            && (self.kind == 0) == (other.kind == 0)
    }
}

/// Both machine views reach the same SYSTEM keys. Publish only the final
/// assignment so the journal sees the original value and counts one claim.
/// Keep key creation and relative list operations in their original order.
pub(super) fn shared_assignments(values: &mut Vec<Value>) {
    let mut seen = BTreeSet::new();
    values.reverse();
    values.retain(|v| {
        if !matches!(v.root, 2 | 18)
            || matches!(v.kind, 0 | super::environment::APPEND | super::environment::PREPEND)
            || !v.key.split('\\').next().unwrap_or("").eq_ignore_ascii_case("SYSTEM")
        {
            return true;
        }
        seen.insert((v.key.to_ascii_uppercase(), v.name.to_ascii_uppercase()))
    });
    values.reverse();
}

/// A row that a package action added to the Registry table.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    id: String,
    root: i16,
    /// Key, name, value and component.
    fields: [String; 4],
}

impl Row {
    /// Property changes of a session mark such a row with this prefix.
    pub const MARK: &'static str = "\u{1}Registry\u{1}";
    /// The same row in the receipt of an installed product.
    pub const RECEIPT: &'static str = "Registry.";

    pub fn parse(id: &str, text: &str) -> Option<Self> {
        let mut parts = text.split('\u{1f}');
        let root = parts.next()?.parse().ok()?;
        let fields = [parts.next()?, parts.next()?, parts.next()?, parts.next()?];
        if !identifier(id)
            || parts.next().is_some()
            || text.len() > 8192
            || fields.iter().any(|f| f.chars().any(char::is_control))
        {
            return None;
        }
        Some(Self { id: id.into(), root, fields: fields.map(String::from) })
    }

    /// Separators of the receipt can occur in the values.
    pub fn receipt(&self) -> String {
        let [key, name, value, component] = &self.fields;
        let text = format!("{}\u{1f}{key}\u{1f}{name}\u{1f}{value}\u{1f}{component}", self.root);
        let hex: String = text.bytes().map(|b| format!("{b:02x}")).collect();
        format!("{}{}={hex}", Self::RECEIPT, self.id)
    }

    pub fn from_receipt(id: &str, hex: &str) -> Option<Self> {
        if hex.len() % 2 != 0 || !hex.is_ascii() {
            return None;
        }
        let bytes = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|p| u8::from_str_radix(core::str::from_utf8(p).ok()?, 16).ok())
            .collect::<Option<Vec<_>>>()?;
        Self::parse(id, core::str::from_utf8(&bytes).ok()?)
    }
}

#[cfg(test)]
fn encode(text: &str, files: &BTreeMap<&str, String>) -> Option<(u32, Vec<u8>)> {
    encode_value(text, files, &BTreeMap::new(), &BTreeMap::new())
}

fn encode_value(
    text: &str,
    files: &BTreeMap<&str, String>,
    directories: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
) -> Option<(u32, Vec<u8>)> {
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
    // A separator between two strings makes a list. One at each end does so for
    // a single string, or for none. One at only one end would extend the
    // existing value, which is not supported.
    if text.contains("[~]") {
        let mut bytes = Vec::new();
        let whole = text.strip_prefix("[~]").and_then(|rest| rest.strip_suffix("[~]"));
        if whole == Some("") {
            return Some((7, alloc::vec![0, 0]));
        }
        for part in whole.unwrap_or(text).split("[~]") {
            let part = expand(part, files, directories, components)?;
            if part.is_empty() {
                return None;
            }
            bytes.extend(part.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        bytes.extend([0, 0]);
        return (bytes.len() <= 8192).then_some((7, bytes));
    }
    let (kind, rest) = if let Some(s) = text.strip_prefix("#%") {
        (2, s)
    } else if text.starts_with("##") {
        (1, &text[1..])
    } else if let Some(num) = text.strip_prefix('#') {
        let num = expand(num, files, directories, components)?;
        // An empty property counts as zero.
        let n = Some(num.as_str()).filter(|n| !n.is_empty()).unwrap_or("0")
            .parse::<u32>()
            .ok()
            .or_else(|| num.parse::<i32>().ok().map(|n| n as u32))?;
        return Some((4, n.to_le_bytes().to_vec()));
    } else {
        (1, text)
    };
    let expanded = expand(rest, files, directories, components)?;
    let bytes = expanded
        .encode_utf16()
        .chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    (bytes.len() <= 8192).then_some((kind, bytes))
}

/// Resolve file, component and directory references in a formatted value.
pub(super) fn expand(
    mut rest: &str,
    files: &BTreeMap<&str, String>,
    directories: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
) -> Option<String> {
    let mut expanded = String::new();
    while let Some((literal, next)) = rest.split_once('[') {
        let (token, tail) = next.split_once(']')?;
        // WXE has no separate DOS short names. Fall back to the installed path.
        let (id, values) = if let Some(id) = token.strip_prefix(['#', '!']) {
            (id, files)
        } else if let Some(id) = token.strip_prefix('$') {
            (id, components)
        } else {
            (token, directories)
        };
        if literal.contains(']') || !identifier(id) {
            return None;
        }
        expanded.push_str(literal);
        let value = values.get(id).map(String::as_str).or_else(|| {
            if id == token {
                super::folders::resolve(super::folders::canonical(id)?)
            } else {
                None
            }
        })?;
        expanded.push_str(value);
        if expanded.len() > 8192 {
            return None;
        }
        rest = tail;
    }
    if rest.contains(']') {
        return None;
    }
    expanded.push_str(rest);
    Some(expanded)
}

// Select the view after expanding HKCR. In a user's Classes tree, a CLSID
// registration can differ by architecture even when its ProgID is shared.
pub(super) fn view(root: u32, key: &str, flags: usize) -> u32 {
    if flags & super::WIN64 == 0 {
        return root;
    }
    if root == 1 {
        let mut parts = key.split('\\');
        let branches = ["CLSID", "DirectShow", "Interface", "Media Type", "MediaFoundation"];
        if !parts.next().is_some_and(|s| s.eq_ignore_ascii_case("Software"))
            || !parts.next().is_some_and(|s| s.eq_ignore_ascii_case("Classes"))
            || !parts.next().is_some_and(|s| branches.iter().any(|b| s.eq_ignore_ascii_case(b)))
        {
            return root;
        }
    }
    root | 16
}

pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    rows: &[Row],
    code: &str,
    all_users: Option<&str>,
    paths: &super::ComponentPaths,
    directories: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
    files: &BTreeMap<&str, String>,
    features: &BTreeMap<&str, bool>,
) -> Option<Vec<Value>> {
    let table = db.get("!Registry").map(Vec::as_slice).unwrap_or_default();
    let n = table.len() / 12;
    if n > 16384 || table.len() != 12 * n || rows.len() > MAX_ROWS {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut destinations = BTreeMap::new();
    let mut values = Vec::new();
    let mut remaining = 16usize * 1024 * 1024;
    let table = (0..n).map(|r| {
        let entry = |col: usize| word(table, 2 * (col * n + r));
        let text = |col: usize| pool.get(entry(col)?).copied();
        let value = (text(4)?, entry(4)? == 0);
        Some((text(0)?, (entry(1)? ^ 0x8000) as i16, text(2)?, text(3)?, value, text(5)?))
    });
    let added = rows.iter().map(|row| {
        let [key, name, value, component] = &row.fields;
        let value = (value.as_str(), value.is_empty());
        Some((row.id.as_str(), row.root, key.as_str(), name.as_str(), value, component.as_str()))
    });
    for row in table.chain(added) {
        let (id, mut root, key, name, (value, no_value), component) = row?;
        if !identifier(id) || !ids.insert(id) {
            return None;
        }
        let (_, _, active, flags) = paths.get(component)?;
        if !active {
            continue;
        }
        // "-" names a key that only a removal deletes.
        if name == "-" && no_value {
            continue;
        }
        let mut key = expand(key, files, directories, components)?;
        let name = expand(name, files, directories, components)?;
        // "*" stands for a key that a removal deletes with its contents. The
        // key itself is all that this product adds.
        let key_only = matches!(name.as_str(), "+" | "*") && no_value;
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
        {
            return None;
        }
        let root = view(root as u32, &key, *flags);
        let (kind, data) = if key_only {
            (0, Vec::new())
        } else {
            encode_value(value, files, directories, components)?
        };
        let dest = (root, key.to_ascii_uppercase(), name.to_ascii_uppercase(), key_only);
        if let Some(&i) = destinations.get(&dest) {
            // The rows are written in their order, so the last one stays.
            let previous: &mut Value = values.get_mut(i)?;
            remaining = remaining.checked_sub(data.len())?;
            (previous.kind, previous.data) = (kind, data);
            continue;
        }
        destinations.insert(dest, values.len());
        remaining = remaining.checked_sub(key.len() + name.len() + data.len())?;
        values.push(Value {
            root,
            key,
            name: if key_only { String::new() } else { name },
            kind,
            data,
        });
    }
    com::plan(db, pool, code, all_users, paths, files, features, &mut values)?;
    Some(values)
}

/// The kind and the bytes of a value that an operation found instead of its own.
pub(super) type Previous = Option<(u32, Vec<u8>)>;

/// Completed changes. The caller checks every destination immediately before
/// updating it and returns different content that it replaced or left alone.
#[derive(Default)]
pub(super) struct Journal<'a>(Vec<(&'a Value, bool, Previous)>);

impl<'a> Journal<'a> {
    /// A failure takes back everything in this journal.
    pub fn apply(
        &mut self,
        values: &'a [Value],
        remove: bool,
        update: &mut impl FnMut(&Value, bool) -> Option<Previous>,
    ) -> bool {
        for value in values {
            let Some(previous) = update(value, remove) else {
                self.undo(update);
                return false;
            };
            self.0.push((value, remove, previous));
        }
        true
    }

    pub fn undo(&mut self, update: &mut impl FnMut(&Value, bool) -> Option<Previous>) {
        while let Some((value, remove, previous)) = self.0.pop() {
            update(value, !remove);
            if let Some((kind, data)) = previous {
                // Publishing brings the content back and adds a claim that
                // the removal gives up again. The value itself stays.
                let (key, name) = (value.key.clone(), value.name.clone());
                let value = Value { root: value.root, key, name, kind, data };
                update(&value, false);
                update(&value, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_registration_views_match_whole_class_branches() {
        use super::super::WIN64;
        for branch in ["CLSID", "DirectShow", "Interface", "Media Type", "MediaFoundation"] {
            let key = format!(r"sOfTWARE\clASSES\{}", branch.to_ascii_lowercase());
            assert_eq!(view(1, &key, WIN64), 17);
            assert_eq!(view(1, &format!(r"{key}\Child\Server"), WIN64 | 4), 17);
            assert_eq!(view(1, &key, 0), 1);
            assert_eq!(view(1, &format!("{key}Other"), WIN64), 1);
        }
        for key in [
            "Software", r"Software\Classes", r"Software\Classes\TypeLib",
            r"Software\Classes\Demo\CLSID", r"Software\Classes2\CLSID", r"Other\Classes\CLSID",
        ] {
            assert_eq!(view(1, key, WIN64), 1);
            assert_eq!(view(2, key, WIN64), 18);
            assert_eq!(view(3, key, WIN64), 19);
        }
    }

    #[test]
    fn per_user_class_servers_have_independent_destinations() {
        let mut paths = BTreeMap::from([
            ("Small", (String::new(), "", true, 0)),
            ("Large", (String::new(), "", true, super::super::WIN64)),
        ]);
        let row = |id: &str, dll: &str| Row {
            id: id.into(),
            root: 0,
            fields: [r"CLSID\Demo\InprocServer32".into(), String::new(), dll.into(), id.into()],
        };
        let rows = [row("Small", "a32.dll"), row("Large", "a64.dll")];
        let run = |paths: &super::super::ComponentPaths| {
            plan(&Streams::new(), &[], &rows, "", None, paths, &BTreeMap::new(),
                 &BTreeMap::new(), &BTreeMap::new(), &BTreeMap::new())
        };
        let values = run(&paths).unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!((values[0].root, values[1].root), (1, 17));
        assert_eq!(values[0].key, values[1].key);
        assert_ne!(values[0].data, values[1].data);
        paths.get_mut("Large").unwrap().3 = 0;
        // In one place the later row counts.
        let values = run(&paths).unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].data[2], b'6');
    }

    fn assignment(root: u32, key: &str, name: &str, kind: u32, size: usize) -> Value {
        Value { root, key: key.into(), name: name.into(), kind, data: vec![0; size] }
    }

    #[test]
    fn only_the_last_machine_system_assignment_is_published() {
        use super::super::environment::{holds, APPEND, PREPEND};
        for (first, last) in [(2, 18), (18, 2)] {
            let mut rows = vec![
                assignment(first, r"SYSTEM\A", "Path", 2, 174),
                assignment(first, r"Software\A", "Path", 2, 174),
                assignment(last, r"Software\A", "Path", 2, 162),
                assignment(first, "Systematic", "Path", 2, 174),
                assignment(last, "Systematic", "Path", 2, 162),
                assignment(1, r"System\A", "path", 1, 10),
                assignment(first, r"System\A", "", 0, 0),
                assignment(last, r"System\A", "", 1, 2),
                assignment(first, r"System\A", "List", APPEND, 4),
                assignment(last, r"System\A", "List", PREPEND, 6),
                assignment(last, r"system\a", "PATH", 2, 162),
            ];
            shared_assignments(&mut rows);
            assert_eq!(rows.len(), 10);
            assert_eq!(rows[0].key, r"Software\A");
            assert_eq!(rows[5].kind, 0);
            assert_eq!((rows[7].kind, rows[8].kind), (APPEND, PREPEND));
            let v = rows.last().unwrap();
            assert_eq!(v.root, last);
            assert!(holds(v, 2, &[0; 162]));
            assert!(!holds(v, 1, &[0; 162]));
            assert!(!holds(v, 2, &[0; 174]));
            assert!(!holds(v, 2, &[1; 162]));
        }
    }

    #[test]
    fn one_system_claim_on_removal_and_rollback_to_the_original_value() {
        let mut rows = vec![
            assignment(2, "SYSTEM", "Path", 2, 174),
            assignment(18, "System", "path", 2, 162),
        ];
        shared_assignments(&mut rows);
        let mut calls = Vec::new();
        let mut journal = Journal::default();
        let mut update = |v: &Value, remove: bool| {
            calls.push((v.root, v.data.len(), remove));
            Some((!remove && v.data.len() == 162).then(|| (2, vec![1; 42])))
        };
        assert!(journal.apply(&rows, false, &mut update));
        journal.undo(&mut update);
        assert_eq!(calls, [(18, 162, false), (18, 162, true), (18, 42, false), (18, 42, true)]);
        calls.clear();
        assert!(journal.apply(&rows, true, &mut |v, remove| {
            calls.push((v.root, v.data.len(), remove));
            Some(None)
        }));
        assert_eq!(calls, [(18, 162, true)]);
    }

    #[test]
    fn typed_values_and_file_references() {
        let files = BTreeMap::from([("Exe", String::from(r"C:\Example\Demo.exe"))]);
        assert_eq!(encode("#-1", &files).unwrap(), (4, vec![255; 4]));
        assert_eq!(encode("#x0012AF", &files).unwrap(), (3, vec![0, 18, 175]));
        assert_eq!(encode("##A", &files).unwrap(), (1, b"#\0A\0\0\0".to_vec()));
        assert_eq!(encode("#%[#Exe]", &files).unwrap().0, 2);
        assert_eq!(encode("[!Exe]", &files), encode("[#Exe]", &files));
        for bad in [
            "#x1",
            "#xZZ",
            "[~]",
            "[#Unknown]",
            "[!Unknown]",
            "[PATH]",
            "a\0b",
        ] {
            assert!(encode(bad, &files).is_none());
        }
    }
    #[test]
    fn rows_of_package_actions() {
        let text = "2\u{1f}Software\\Demo\u{1f}{ID}\u{1f}a;b=c[~]d\u{1f}Cmp";
        let row = Row::parse("row_1", text).unwrap();
        let receipt = row.receipt();
        let (id, hex) = receipt.split_once('=').unwrap();
        assert!(!hex.contains([';', '=']));
        let id = id.strip_prefix(Row::RECEIPT).unwrap();
        assert_eq!(Row::from_receipt(id, hex), Some(row));
        for bad in ["", "2\u{1f}a\u{1f}b\u{1f}c", "x\u{1f}a\u{1f}b\u{1f}c\u{1f}d",
            "2\u{1f}a\nb\u{1f}b\u{1f}c\u{1f}d", "2\u{1f}a\u{1f}b\u{1f}c\u{1f}d\u{1f}e"] {
            assert!(Row::parse("row", bad).is_none());
        }
        assert!(Row::parse("a b", text).is_none());
        assert!(Row::from_receipt("row", "2").is_none());
        let files = BTreeMap::new();
        assert_eq!(encode("a[~]b", &files).unwrap(), (7, b"a\0\0\0b\0\0\0\0\0".to_vec()));
        assert_eq!(encode("[~]a[~]", &files).unwrap(), (7, b"a\0\0\0\0\0".to_vec()));
        assert_eq!(encode("[~]a[~]b[~]", &files), encode("a[~]b", &files));
        assert_eq!(encode("[~][~]", &files).unwrap(), (7, vec![0, 0]));
        for bad in ["[~]a", "a[~]", "a[~][~]b", "[~]a[~][~]b[~]"] {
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
        assert!(!Journal::default().apply(&values, false, &mut |v, remove| {
            recorded.push((v.data[0], remove));
            // The second value replaces other content.
            (v.data[0] != 2).then(|| (v.data[0] == 1 && !remove).then(|| (4, vec![9])))
        }));
        assert_eq!(
            recorded,
            [(0, false), (1, false), (2, false), (1, true), (9, false), (9, true), (0, true)]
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
    #[ignore = "requires WiX 4 NetFx integration fixture"]
    fn mixed_component_plan() {
        use super::super::{appsearch, compound, options::Options, plan};
        let msi = std::fs::read(std::env::var("WXE_TEST_NETFX_MSI").unwrap()).unwrap();
        let mut db = compound::decode(&msi).unwrap();
        let mut opts = Options::parse("ADDLOCAL=ALL ADVERTISE=VSTOCLR40").unwrap();
        opts.search = Some(appsearch::query(&db, &opts, |_, _, _| Ok(None)).unwrap());
        opts.registry = true;
        opts.immediate = true;
        opts.deferred = true;
        opts.empty_native_schedule = true;
        let package = plan(&db, &opts).unwrap();
        assert!(package.multi_root);
        assert!(package.registry.iter().any(|v| v.root == 18));
        assert!(package.registry.iter().any(|v| v.root == 2));
        assert!(package
            .registry
            .iter()
            .any(|v| v.key.ends_with(r"\SharedDLLs") && v.kind == 4));
        assert_eq!(package.script.len(), 2);

        // A registry key path must reference a row owned by this component.
        let table = db.get_mut("!Component").unwrap();
        let count = table.len() / 12;
        let registry_row = (0..count)
            .find(|i| word(table, 2 * (3 * count + i)).unwrap() & 4 != 0)
            .unwrap();
        let offset = 2 * (5 * count + registry_row);
        table[offset..offset + 2].fill(0);
        assert!(plan(&db, &opts).is_none());
    }

    #[test]
    fn registry_directory_references() {
        let dirs = BTreeMap::from([("Root", String::from("C:\\Demo\\"))]);
        let components = BTreeMap::from([("Cmp", String::from("C:\\Common"))]);
        let expanded = encode_value(
            "[$Cmp];[Root]file.txt",
            &BTreeMap::new(),
            &dirs,
            &components,
        )
        .unwrap();
        let expected = "C:\\Common;C:\\Demo\\file.txt\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(expanded, (1, expected));
        assert!(encode_value("[MISSING]", &BTreeMap::new(), &dirs, &components).is_none());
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
