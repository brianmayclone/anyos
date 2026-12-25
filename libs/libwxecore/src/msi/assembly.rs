//! Package-owned managed key paths and native manifest paths. These are
//! transactional installer records, independent of loader activation contexts.
use super::{registry::Value, sequence::identifier, word, ComponentPaths, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

const INDEX: &str = r"Software\anyOS\WXE\Installer\Assemblies";
const WIN32_INDEX: &str = r"Software\anyOS\WXE\Installer\Win32Assemblies";

fn display(fields: &BTreeMap<&str, &str>, native: bool) -> Option<String> {
    let name = match (fields.get("name"), fields.get("Name")) {
        (Some(name), None) => *name,
        (None, Some(name)) if native => *name,
        _ => return None,
    };
    if native {
        // Only fully qualified Win32 identities with an external manifest.
        // Reject extra fields rather than dropping part of the identity.
        if fields.len() != 5
            || !matches!(*fields.get("type")?, "win32" | "win32-policy")
            || !matches!(
                *fields.get("processorArchitecture")?,
                "x86" | "amd64" | "arm64"
            )
            || !fields.contains_key("publicKeyToken")
            || name.split('.').any(str::is_empty)
        {
            return None;
        }
    } else if fields.contains_key("type") {
        return None;
    }
    let version = *fields.get("version")?;
    if version.split('.').count() != 4 || !version.split('.').all(|v| v.parse::<u16>().is_ok()) {
        return None;
    }
    let mut result = format!("{name}, Version={version}");
    for (field, label) in [
        ("culture", "Culture"),
        ("publicKeyToken", "PublicKeyToken"),
        ("processorArchitecture", "ProcessorArchitecture"),
    ] {
        if let Some(value) = fields.get(field) {
            if field == "publicKeyToken"
                && (value.len() != 16 || !value.bytes().all(|c| c.is_ascii_hexdigit()))
            {
                return None;
            }
            result.push_str(&format!(", {label}={value}"));
        }
    }
    if native {
        result.push_str(", Type=");
        result.push_str(fields.get("type")?);
    }
    Some(result)
}

// The loader looks for the identity up to the version. The rest tells
// folders of other installers apart.
fn store_name(fields: &BTreeMap<&str, &str>) -> Option<String> {
    let name = fields.get("name").or_else(|| fields.get("Name"))?;
    let stem = format!(
        "{}_{name}_{}_{}",
        fields.get("processorArchitecture")?,
        fields.get("publicKeyToken")?,
        fields.get("version")?
    );
    let hash = stem.bytes().fold(0xcbf29ce484222325u64, |h, c| {
        (h ^ u64::from(c.to_ascii_lowercase())).wrapping_mul(0x100000001b3)
    });
    Some(format!("{stem}_none_{hash:016x}"))
}

/// Folders of shared assemblies by component. They replace the directory in
/// the Component table.
pub(super) fn stores<'a>(db: &Streams, pool: &[&'a str]) -> Option<BTreeMap<&'a str, String>> {
    Some(
        entries(db, pool)?
            .into_iter()
            .filter_map(|e| Some((e.component, format!("Windows/WinSxS/{}", e.store?))))
            .collect(),
    )
}

struct Entry<'a> {
    component: &'a str,
    feature: &'a str,
    manifest: &'a str,
    application: &'a str,
    native: bool,
    display: String,
    /// Folder of a shared Win32 assembly in the side-by-side store.
    store: Option<String>,
}

fn entries<'a>(db: &Streams, pool: &[&'a str]) -> Option<Vec<Entry<'a>>> {
    let table = db.get("!MsiAssembly")?;
    let names = db.get("!MsiAssemblyName")?;
    let n = table.len() / 10;
    let m = names.len() / 6;
    if n == 0 || n > 4096 || table.len() != 10 * n || m > 6 * n || names.len() != 6 * m {
        return None;
    }
    let mut fields = BTreeMap::<_, BTreeMap<_, _>>::new();
    for r in 0..m {
        let text = |c: usize| pool.get(word(names, 2 * (c * m + r))?).copied();
        let (id, field, value) = (text(0)?, text(1)?, text(2)?);
        if !matches!(
            field,
            "name"
                | "Name"
                | "type"
                | "version"
                | "culture"
                | "publicKeyToken"
                | "fileVersion"
                | "processorArchitecture"
        ) || value.is_empty()
            || value.len() > 255
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            || fields.entry(id).or_default().insert(field, value).is_some()
        {
            return None;
        }
    }
    let links = db.get("!FeatureComponents")?;
    let count = links.len() / 4;
    if count > 16384 || 4 * count != links.len() {
        return None;
    }
    let mut members = BTreeSet::new();
    for r in 0..count {
        members.insert((
            *pool.get(word(links, 2 * r)?)?,
            *pool.get(word(links, 2 * (count + r))?)?,
        ));
    }
    let mut result = Vec::new();
    for r in 0..n {
        let text = |c: usize| pool.get(word(table, 2 * (c * n + r))?).copied();
        let (component, feature, manifest, application) = (text(0)?, text(1)?, text(2)?, text(3)?);
        let native = match word(table, 2 * (4 * n + r))? {
            0 | 0x8000 => false,
            0x8001 if !manifest.is_empty() => true,
            _ => return None,
        };
        if !members.contains(&(feature, component))
            || [manifest, application]
                .iter()
                .any(|id| !id.is_empty() && !identifier(id))
        {
            return None;
        }
        let identity = fields.remove(component)?;
        let store = (native && application.is_empty())
            .then(|| store_name(&identity))
            .flatten();
        result.push(Entry {
            store,
            component,
            feature,
            manifest,
            application,
            native,
            display: display(&identity, native)?,
        });
    }
    fields.is_empty().then_some(result)
}

// The active file map contains paths only. Check both file references against
// the package before selection so an inactive row cannot hide a foreign owner.
fn file_owners<'a>(db: &Streams, pool: &[&'a str]) -> Option<BTreeMap<&'a str, &'a str>> {
    let table = db.get("!File")?;
    let width = super::table_width(db, pool, "File")?;
    if !matches!(width, 18 | 20) || table.len() % width != 0 {
        return None;
    }
    let rows = table.len() / width;
    let mut owners = BTreeMap::new();
    for r in 0..rows {
        let id = *pool.get(word(table, 2 * r)?)?;
        let owner = *pool.get(word(table, 2 * (rows + r))?)?;
        if owners.insert(id, owner).is_some() {
            return None;
        }
    }
    Some(owners)
}

// Registry component escaping leaves 248 units after the value prefix.
// Keep published short names stable. The compact bucket is only an index:
// the reader must match the complete identity stored alongside the path.
fn index_name(id: &str) -> Option<String> {
    let mut len = 0;
    let mut bucket = 0xcbf29ce484222325u64;
    for unit in id.encode_utf16() {
        let c = if (97..=122).contains(&unit) {
            unit - 32
        } else {
            unit
        };
        len += if matches!(c, 65..=90 | 48..=57 | 95 | 45) {
            1
        } else {
            5
        };
        bucket = (bucket ^ u64::from(c)).wrapping_mul(0x100000001b3);
    }
    (len > 248).then(|| format!("LONG_{bucket:016X}"))
}

pub(super) fn publish(
    db: &Streams,
    pool: &[&str],
    all_users: Option<&str>,
    paths: &ComponentPaths,
    selected: &BTreeMap<&str, bool>,
    files: &BTreeMap<&str, String>,
    values: &mut Vec<Value>,
) -> Option<()> {
    let root = match all_users {
        None | Some("") => 1,
        Some("1") => 2,
        _ => return None,
    };
    let mut used = BTreeSet::new();
    for v in values.iter().filter(|v| v.root == root) {
        for key in [INDEX, WIN32_INDEX] {
            if v.key.eq_ignore_ascii_case(key) {
                used.insert((key, v.name.to_ascii_uppercase()));
            }
        }
    }
    let entries = entries(db, pool)?;
    let mut shared = BTreeSet::new();
    let mut owners = BTreeMap::new();
    if entries.iter().any(|e| e.native) {
        owners = file_owners(db, pool)?;
    }
    for entry in entries {
        let (_, key, active, flags) = paths.get(entry.component)?;
        if entry.native
            && (flags & super::REG_KEY != 0
                || !identifier(key)
                || owners.get(key)? != &entry.component
                || owners.get(entry.manifest)? != &entry.component)
        {
            return None;
        }
        if !*selected.get(entry.feature)? || !active {
            continue;
        }
        let key_path = files.get(key)?;
        let (branch, path) = if entry.native {
            let manifest = files.get(entry.manifest)?;
            let name = manifest.to_ascii_lowercase();
            if !name.ends_with(".manifest") && !name.ends_with(".policy") {
                return None;
            }
            (WIN32_INDEX, manifest)
        } else {
            if !entry.manifest.is_empty() {
                files.get(entry.manifest)?;
            }
            (INDEX, key_path)
        };
        let mut name = entry.display;
        if !entry.application.is_empty() {
            name.push('|');
            name.push_str(files.get(entry.application)?);
        }
        // The global assembly cache holds an identity once, even if a 32-bit and
        // a 64-bit component of the package both bring it.
        if !entry.native && entry.application.is_empty() && !shared.insert(name.to_ascii_uppercase()) {
            continue;
        }
        let compact = index_name(&name);
        let index = compact.as_ref().unwrap_or(&name);
        if name.len() >= 480 || !used.insert((branch, index.to_ascii_uppercase())) {
            return None;
        }
        let prefix = compact.as_ref().map(|_| name.as_str());
        let data = prefix
            .into_iter()
            .flat_map(|id| id.encode_utf16().chain(core::iter::once(0)))
            .chain(path.encode_utf16())
            .chain(core::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        values.push(Value {
            root,
            key: branch.into(),
            kind: if compact.is_some() { 3 } else { 1 },
            name: compact.unwrap_or(name),
            data,
        });
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_names_match_the_loader() {
        let fields = BTreeMap::from([
            ("name", "Microsoft.VC80.CRT"),
            ("processorArchitecture", "x86"),
            ("publicKeyToken", "1fc8b3b9a1e18e3b"),
            ("version", "8.0.50727.762"),
        ]);
        let name = store_name(&fields).unwrap();
        assert!(name.starts_with("x86_Microsoft.VC80.CRT_1fc8b3b9a1e18e3b_8.0.50727.762_none_"));
        let mut other = fields.clone();
        other.insert("version", "8.0.50727.42");
        assert_ne!(store_name(&other).unwrap()[..], name[..]);
        other.remove("publicKeyToken");
        assert!(store_name(&other).is_none());
    }

    #[test]
    fn native_manifest_registration() {
        let mut pool = [
            "",
            "Main",
            "Feature",
            "Key",
            "Manifest",
            "Name",
            "Probe.Native",
            "version",
            "1.2.3.4",
            "publicKeyToken",
            "0123456789abcdef",
            "processorArchitecture",
            "x86",
            "type",
            "win32",
            "File",
            "Other",
        ];
        let mut db = Streams::new();
        let words = |v: &[u16]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!MsiAssembly".into(), words(&[1, 2, 4, 0, 0x8001]));
        db.insert(
            "!MsiAssemblyName".into(),
            words(&[1, 1, 1, 1, 1, 5, 7, 9, 11, 13, 6, 8, 10, 12, 14]),
        );
        db.insert("!FeatureComponents".into(), words(&[2, 1]));
        let mut table = words(&[3, 4, 1, 1]);
        table.resize(36, 0);
        db.insert("!File".into(), table);
        // File has seven two-byte columns and one four-byte size field.
        db.insert(
            "!_Columns".into(),
            words(&[
                15, 15, 15, 15, 15, 15, 15, 15, 0x8001, 0x8002, 0x8003, 0x8004, 0x8005, 0x8006,
                0x8007, 0x8008, 0, 0, 0, 0, 0, 0, 0, 0, 0xad48, 0x8d48, 0x8dff, 0x8104, 0x9d48,
                0x9d14, 0x9102, 0x8102,
            ]),
        );
        let paths = ComponentPaths::from([("Main", (String::new(), "Key", true, 0))]);
        let mut files = BTreeMap::from([
            ("Key", String::from(r"C:\lib.dll")),
            ("Manifest", String::from(r"C:\lib.Manifest")),
        ]);
        let run = |db: &Streams, pool: &[&str], files: &BTreeMap<&str, String>, enabled: bool| {
            let mut values = Vec::new();
            publish(
                db,
                pool,
                Some("1"),
                &paths,
                &BTreeMap::from([("Feature", enabled)]),
                files,
                &mut values,
            )?;
            Some(values)
        };
        let mut values = run(&db, &pool, &files, true).unwrap();
        assert_eq!(values.len(), 1);
        let value = &values[0];
        assert_eq!(value.root, 2);
        assert_eq!(value.key, WIN32_INDEX);
        assert_eq!(value.name,"Probe.Native, Version=1.2.3.4, PublicKeyToken=0123456789abcdef, ProcessorArchitecture=x86, Type=win32");
        assert_eq!(value.kind, 1);
        assert_eq!(
            value.data,
            "C:\\lib.Manifest\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        );
        assert!(publish(
            &db,
            &pool,
            Some("1"),
            &paths,
            &BTreeMap::from([("Feature", true)]),
            &files,
            &mut values
        )
        .is_none());
        for (i, bad) in [
            (6, ".invalid"),
            (8, "1.2.3.65536"),
            (10, "000000000000000x"),
            (12, "any"),
            (13, "name"),
            (14, "managed"),
        ] {
            let original = pool[i];
            pool[i] = bad;
            assert!(run(&db, &pool, &files, true).is_none(), "{bad}");
            pool[i] = original;
        }
        for (table, offset, bad) in [
            ("!File", 4, 16),
            ("!File", 6, 16),
            ("!MsiAssembly", 4, 0),
            ("!MsiAssembly", 8, 0x8000),
            ("!MsiAssembly", 8, 0x8003),
        ] {
            let bytes = &mut db.get_mut(table).unwrap()[offset..offset + 2];
            let original = bytes.to_vec();
            bytes.copy_from_slice(&(bad as u16).to_le_bytes());
            assert!(run(&db, &pool, &files, false).is_none());
            db.get_mut(table).unwrap()[offset..offset + 2].copy_from_slice(&original);
        }
        files.remove("Manifest");
        assert!(run(&db, &pool, &files, true).is_none());
        assert!(run(&db, &pool, &files, false).unwrap().is_empty());
    }

    #[test]
    fn escaped_registry_boundary() {
        let fitting = format!("{}abc", ".".repeat(49));
        assert!(index_name(&fitting).is_none());
        let long = format!("{fitting}x");
        let bucket = index_name(&long).unwrap();
        assert_eq!(bucket.len(), 21);
        assert_eq!(index_name(&long.to_ascii_uppercase()).unwrap(), bucket);
        assert_ne!(index_name(&format!("{long}|C:\\Test.exe")).unwrap(), bucket);
    }

    #[test]
    #[ignore = "Set WXE_TEST_ASSEMBLY_MSI to the package from build-msi-conditional.sh --assembly"]
    fn publish_selected_assemblies() {
        let input = std::fs::read(std::env::var("WXE_TEST_ASSEMBLY_MSI").unwrap()).unwrap();
        let mut db = super::super::compound::decode(&input).unwrap();
        let mut options = super::super::options::Options::default();
        options.registry = true;
        let main = super::super::plan(&db, &options).unwrap();
        assert_eq!(main.registry.len(), 1);
        assert_eq!(
            main.registry[0].name,
            "AnyMsi.Probe, Version=1.0.0.0, Culture=neutral"
        );
        options.values.insert("ADDLOCAL".into(), "ALL".into());
        let all = super::super::plan(&db, &options).unwrap();
        assert_eq!(all.registry.len(), 2);
        assert!(all.registry.iter().any(|v| v
            .name
            .ends_with(r"|C:\Program Files (x86)\MsiFeatures\shared.txt")));
        db.get_mut("!MsiAssembly").unwrap()[16..18].copy_from_slice(&0x8001u16.to_le_bytes());
        assert!(super::super::plan(&db, &options).is_none());
    }
}
