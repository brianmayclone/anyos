//! Package-owned .NET assembly identities for MsiProvideAssemblyW.
//! Publication uses the caller's existing Registry transaction, never the host GAC.
use super::{registry::Value, sequence::identifier, word, ComponentPaths, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

const INDEX: &str = r"Software\anyOS\WXE\Installer\Assemblies";

fn display(fields: &BTreeMap<&str, &str>) -> Option<String> {
    let name = *fields.get("name")?;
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
    Some(result)
}

struct Entry<'a> {
    component: &'a str,
    feature: &'a str,
    manifest: &'a str,
    application: &'a str,
    display: String,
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
        if !members.contains(&(feature, component))
            || !matches!(word(table, 2 * (4 * n + r))?, 0 | 0x8000)
            || [manifest, application]
                .iter()
                .any(|id| !id.is_empty() && !identifier(id))
        {
            return None;
        }
        result.push(Entry {
            component,
            feature,
            manifest,
            application,
            display: display(&fields.remove(component)?)?,
        });
    }
    fields.is_empty().then_some(result)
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
    for v in values
        .iter()
        .filter(|v| v.root == root && v.key.eq_ignore_ascii_case(INDEX))
    {
        used.insert(v.name.to_ascii_uppercase());
    }
    for entry in entries(db, pool)? {
        let (_, key, active, _) = paths.get(entry.component)?;
        if !active || !*selected.get(entry.feature)? {
            continue;
        }
        let path = files.get(key)?;
        if !entry.manifest.is_empty() {
            files.get(entry.manifest)?;
        }
        let mut name = entry.display;
        if !entry.application.is_empty() {
            name.push('|');
            name.push_str(files.get(entry.application)?);
        }
        let compact = index_name(&name);
        let index = compact.as_ref().unwrap_or(&name);
        if name.len() >= 480 || !used.insert(index.to_ascii_uppercase()) {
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
            key: INDEX.into(),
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
