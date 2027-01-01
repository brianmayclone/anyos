//! Prepare local COM registration in the same transaction as Registry rows.
//! Only enabled components with an installed file key path can publish a server.
use super::super::product_code;
use super::{extension, word, BTreeMap, BTreeSet, Streams, String, Value, Vec};
use alloc::format;

fn rows<'a, const N: usize>(
    db: &'a Streams,
    name: &str,
    pool: &[&'a str],
) -> Option<Vec<[&'a str; N]>> {
    let Some(table) = db.get(name) else {
        return Some(Vec::new());
    };
    let n = table.len() / (2 * N);
    if n > 4096 || table.len() != 2 * N * n {
        return None;
    }
    let mut result = Vec::with_capacity(n);
    for r in 0..n {
        let mut row = [""; N];
        for (c, field) in row.iter_mut().enumerate() {
            let raw = word(table, 2 * (c * n + r))?;
            // Integer icon, activation and attribute columns are optional.
            // Non-default settings need separate handling.
            if matches!(
                (name, c),
                ("!Class", 8 | 12) | ("!AppId", 5 | 6)
            ) {
                if raw != 0 && raw != 0x8000 {
                    return None;
                }
            } else if (name, c) == ("!ProgId", 5) {
                // Only the first icon of a file, which is what null means, too.
                if raw != 0 && raw != 0x8000 {
                    return None;
                }
            } else {
                *field = pool.get(raw)?;
            }
        }
        result.push(row);
    }
    Some(result)
}

pub(super) fn prog_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    code: &str,
    all_users: Option<&str>,
    paths: &super::super::ComponentPaths,
    files: &BTreeMap<&str, String>,
    features: &BTreeMap<&str, bool>,
    values: &mut Vec<Value>,
) -> Option<()> {
    if !["!Class", "!ProgId", "!AppId", "!Extension", "!Verb", "!MIME"]
        .iter()
        .any(|k| db.get(*k).is_some_and(|t| !t.is_empty()))
    {
        return Some(());
    }
    let root = match all_users {
        None | Some("") => 1,
        Some("1") => 2,
        _ => return None,
    };
    let mut apps = BTreeSet::new();
    for [id, server, service, parameters, surrogate, _, _] in rows(db, "!AppId", pool)? {
        if !product_code(id)
            || !apps.insert(id)
            || [server, service, parameters, surrogate]
                .iter()
                .any(|s| !s.is_empty())
        {
            return None;
        }
    }
    let mut progs = BTreeMap::new();
    let mut aliases = BTreeMap::new();
    let mut types = BTreeMap::new();
    for [id, parent, cls, description, icon, _] in rows(db, "!ProgId", pool)? {
        if !prog_id(id) || (!icon.is_empty() && !parent.is_empty()) {
            return None;
        }
        let icon = if icon.is_empty() {
            String::new()
        } else {
            format!("C:\\{},0", super::super::shortcut::icon_path(code, icon, all_users.is_some()).replace('/', "\\"))
        };
        if parent.is_empty() {
            if cls.is_empty() {
                // It belongs to an extension.
                if types.insert(id, (description, icon)).is_some() || progs.contains_key(id) {
                    return None;
                }
            } else if !product_code(cls) || types.contains_key(id) || progs.insert(id, (cls, description, icon)).is_some() {
                return None;
            }
        } else if !cls.is_empty() || aliases.insert(parent, (id, description)).is_some() {
            return None;
        }
    }
    let parts = db.get("!Component")?;
    let count = parts.len() / 12;
    if count > 4096 || parts.len() != count * 12 {
        return None;
    }
    let mut key_files = BTreeMap::new();
    for i in 0..count {
        let id = *pool.get(word(parts, 2 * i)?)?;
        let key = *pool.get(word(parts, 2 * (5 * count + i))?)?;
        if key_files.insert(id, key).is_some() {
            return None;
        }
    }
    let links = db.get("!FeatureComponents")?;
    let n = links.len() / 4;
    if n > 16384 || links.len() != 4 * n {
        return None;
    }
    let mut membership = BTreeSet::new();
    for r in 0..n {
        let feature = *pool.get(word(links, 2 * r)?)?;
        let component = *pool.get(word(links, 2 * (n + r))?)?;
        membership.insert((feature, component));
    }
    let mut target = Classes::new(values)?;
    let mut classes = BTreeSet::new();
    let mut servers = BTreeSet::new();
    for [id, context, component, prog, description, app, mask, icon, _, handler, argument, feature, _] in
        rows(db, "!Class", pool)?
    {
        if !product_code(id)
            || !servers.insert((id, context, component))
            || !membership.contains(&(feature, component))
            || !matches!(context, "InprocServer32" | "LocalServer32")
            || !(handler.is_empty() || context == "LocalServer32" && (prog_id(handler) || handler == "2"))
            || [mask, icon, argument]
                .iter()
                .any(|s| !s.is_empty())
            || (!app.is_empty() && !apps.contains(app))
        {
            return None;
        }
        // One of several components can bring the server for this processor.
        classes.insert(id);
        let program = if prog.is_empty() {
            None
        } else {
            let (class, desc, icon) = progs.remove(prog)?;
            if class != id {
                return None;
            }
            Some((desc, icon, aliases.remove(prog)))
        };
        let key = *key_files.get(component)?;
        let (_, _, active, flags) = paths.get(component)?;
        if !*features.get(feature)? || !active {
            continue;
        }
        let mut publish = |key: &str, name: &str, text: &str| {
            let view = super::view(root, &format!(r"Software\Classes\{key}"), *flags);
            target.publish(view, key, name, text)
        };
        let path = files.get(key)?;
        let cls = format!(r"CLSID\{id}");
        if !description.is_empty() {
            publish(&cls, "", description)?;
        }
        let server = format!(r"{cls}\{context}");
        if context == "LocalServer32" {
            publish(&server, "", &format!("\"{path}\""))?;
        } else {
            publish(&server, "", path)?;
        }
        if !handler.is_empty() {
            // The number stands for the handler of the system.
            let handler = if handler == "2" { "ole32.dll" } else { handler };
            publish(&format!(r"{cls}\InprocHandler32"), "", handler)?;
        }
        if !app.is_empty() {
            publish(&cls, "AppID", app)?;
        }
        if let Some((desc, icon, alias)) = program {
            publish(&format!(r"{cls}\ProgID"), "", prog)?;
            publish(&format!(r"{prog}\CLSID"), "", id)?;
            if !desc.is_empty() {
                publish(prog, "", desc)?;
            }
            if !icon.is_empty() {
                publish(&format!(r"{prog}\DefaultIcon"), "", &icon)?;
            }
            if let Some((name, description)) = alias {
                publish(&format!(r"{cls}\VersionIndependentProgID"), "", name)?;
                publish(&format!(r"{name}\CLSID"), "", id)?;
                publish(&format!(r"{name}\CurVer"), "", prog)?;
                if !description.is_empty() {
                    publish(name, "", description)?;
                }
            }
        }
    }
    // A validated AppId row only participates when referenced by Class.
    // Some packages instead publish the entire class through Registry. Then
    // the names of the class are registered there as well.
    aliases.retain(|parent, _| progs.get(parent).is_none_or(|(class, _, _)| classes.contains(class)));
    progs.retain(|_, (class, _, _)| classes.contains(class));
    if !progs.is_empty() || !aliases.is_empty() {
        return None;
    }
    let owners = extension::Owners { paths, keys: &key_files, files, features, membership: &membership };
    extension::plan(db, pool, root, &owners, types, &mut target)
}

/// Adds values below the classes and refuses two for one place. A row of the
/// Registry table comes later in the installation and keeps its place.
pub(super) struct Classes<'a> {
    values: &'a mut Vec<Value>,
    given: BTreeSet<(u32, String, String)>,
    keys: BTreeSet<(u32, String, String)>,
    left: usize,
}

impl<'a> Classes<'a> {
    pub fn new(values: &'a mut Vec<Value>) -> Option<Self> {
        let mut given = BTreeSet::new();
        let mut left = 16usize * 1024 * 1024;
        for v in values.iter() {
            left = left.checked_sub(v.key.len() + v.name.len() + v.data.len())?;
            given.insert((v.root, v.key.to_ascii_uppercase(), v.name.to_ascii_uppercase()));
        }
        Some(Self { values, given, keys: BTreeSet::new(), left })
    }

    pub fn publish(&mut self, root: u32, key: &str, name: &str, text: &str) -> Option<()> {
        let key = format!(r"Software\Classes\{key}");
        let place = (root, key.to_ascii_uppercase(), name.to_ascii_uppercase());
        let given = self.given.contains(&place);
        if key.len() >= 480 || text.len() > 8192 || text.contains(['\0', '[', ']']) || !self.keys.insert(place) {
            return None;
        }
        if given {
            return Some(());
        }
        let data: Vec<_> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        if data.len() > 8192 {
            return None;
        }
        self.left = self.left.checked_sub(key.len() + name.len() + data.len())?;
        self.values.push(Value { root, key, name: name.into(), kind: 1, data });
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_class_and_progid_from_one_component_use_different_views() {
        let pool = [
            "", "{12345678-1234-1234-1234-123456789012}", "InprocServer32",
            "Server", "Demo.Viewer", "Main", "Dll",
        ];
        let row = |words: &[u16]| words.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        let db = Streams::from([
            ("!Class".into(), row(&[1, 2, 3, 4, 0, 0, 0, 0, 0, 0, 0, 5, 0])),
            ("!ProgId".into(), row(&[4, 0, 1, 0, 0, 0])),
            ("!Component".into(), row(&[3, 0, 0, 0, 0, 6])),
            ("!FeatureComponents".into(), row(&[5, 3])),
        ]);
        let paths = BTreeMap::from([("Server", (String::new(), "Dll", true, super::super::super::WIN64))]);
        let files = BTreeMap::from([("Dll", String::from(r"C:\Demo.dll"))]);
        let features = BTreeMap::from([("Main", true)]);
        let mut values = Vec::new();
        plan(&db, &pool, "", None, &paths, &files, &features, &mut values).unwrap();
        assert_eq!(values.len(), 3);
        for value in values {
            if value.key.starts_with("Software\\Classes\\CLSID\\") {
                assert_eq!(value.root, 17);
            } else {
                assert_eq!(value.key, r"Software\Classes\Demo.Viewer\CLSID");
                assert_eq!(value.root, 1);
            }
        }
    }

    #[test]
    #[ignore = "Set WXE_TEST_COM_MSI to the package from build-msi-com.sh"]
    fn class_registration() {
        let data = std::fs::read(std::env::var("WXE_TEST_COM_MSI").unwrap()).unwrap();
        let mut db = super::super::super::compound::decode(&data).unwrap();
        let mut options = super::super::super::options::Options::default();
        options.registry = true;
        let package = super::super::super::plan(&db, &options).unwrap();
        assert_eq!(package.registry.len(), 10);
        assert!(package
            .registry
            .iter()
            .any(|v| v.key.ends_with(r"AnyMsi.Probe\CurVer") && v.root == 1));
        assert!(package
            .registry
            .iter()
            .all(|v| !v.key.ends_with("InprocServer32")));
        let table = db.get_mut("!AppId").unwrap();
        table[2..4].copy_from_slice(&1u16.to_le_bytes());
        assert!(super::super::super::plan(&db, &options).is_none());
    }
}
