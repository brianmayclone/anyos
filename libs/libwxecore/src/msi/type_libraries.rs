//! Type libraries of a package (RegisterTypeLibraries). The library is the key
//! file of its component. Registering it also names the interfaces inside, so
//! the library itself is read before anything is installed.
use super::{product_code, registry::Value, table_width, word, Content, Streams};
use crate::typelib::{iid_text, registration, Registration};
use alloc::{collections::{BTreeMap, BTreeSet}, format, string::String, vec::Vec};

const MAX_LIBRARY: usize = 16 * 1024 * 1024;

pub(super) struct Library<'a> {
    id: &'a str,
    component: &'a str,
    description: &'a str,
    help: &'a str,
    feature: &'a str,
    file: &'a str,
    found: Option<Registration>,
}

/// The rows of the TypeLib table. None if a row is malformed.
pub(super) fn rows<'a>(
    db: &Streams,
    pool: &[&'a str],
    paths: &super::ComponentPaths<'a>,
) -> Option<Vec<Library<'a>>> {
    let Some(table) = db.get("!TypeLib").filter(|t| !t.is_empty()) else {
        return Some(Vec::new());
    };
    // LibID, Language, Component_, Version (4 bytes), Description,
    // Directory_, Feature_ and Cost (4 bytes)
    let n = table.len() / 20;
    if n > 4096 || n * 20 != table.len() || table_width(db, pool, "TypeLib")? != 20 {
        return None;
    }
    let text = |at: usize, row: usize| pool.get(word(table, at * n + 2 * row)?).copied();
    let mut result = Vec::with_capacity(n);
    for r in 0..n {
        let (id, component) = (text(0, r)?, text(4, r)?);
        let (_, file, _, flags) = paths.get(component)?;
        if !product_code(id) || file.is_empty() || flags & super::REG_KEY != 0 {
            return None;
        }
        result.push(Library {
            id,
            component,
            description: text(10, r)?,
            help: text(12, r)?,
            feature: text(14, r)?,
            file: *file,
            found: None,
        });
    }
    Some(result)
}

/// Look into a file of the package.
pub(super) fn read<T: Content>(
    libraries: &mut [Library<'_>],
    file: &str,
    path: &str,
    bytes: &T,
) -> Option<()> {
    for library in libraries.iter_mut().filter(|l| l.file == file) {
        if bytes.len() > MAX_LIBRARY {
            return None;
        }
        let found = registration(&bytes.whole(path)?)?;
        if !iid_text(&found.id).eq_ignore_ascii_case(library.id) {
            return None;
        }
        library.found = Some(found);
    }
    Some(())
}

/// Add the values of a registration. Registry rows are written afterwards on
/// Windows, so a value that such a row already sets keeps its content.
pub(super) fn publish(
    libraries: &[Library<'_>],
    all_users: Option<&str>,
    paths: &super::ComponentPaths<'_>,
    directories: &BTreeMap<&str, String>,
    files: &BTreeMap<&str, String>,
    features: &BTreeMap<&str, bool>,
    values: &mut Vec<Value>,
) -> Option<()> {
    if libraries.is_empty() {
        return Some(());
    }
    let user = match all_users {
        None | Some("") => true,
        Some("1") => false,
        _ => return None,
    };
    let place = |v: &Value| (v.root, v.key.to_ascii_uppercase(), v.name.to_ascii_uppercase());
    let mut taken: BTreeSet<_> = values.iter().filter(|v| v.kind != 0).map(place).collect();
    for library in libraries {
        let (_, _, active, flags) = paths.get(library.component)?;
        if !active || !*features.get(library.feature)? {
            continue;
        }
        let wide = flags & super::WIN64 != 0;
        let root = if user { 1 } else if wide { 18 } else { 2 };
        let found = library.found.as_ref()?;
        let path = files.get(library.file)?;
        let mut set = |key: String, name: &str, text: &str| {
            let data: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let value = Value { root, key: format!(r"Software\Classes\{key}"), name: name.into(), kind: 1, data };
            if value.key.len() >= 480 || value.data.len() > 8192 || text.contains('\0') {
                return None;
            }
            if taken.insert(place(&value)) {
                values.push(value);
            }
            Some(())
        };
        let id = iid_text(&found.id);
        let version = format!("{:x}.{:x}", found.major, found.minor);
        let base = format!(r"TypeLib\{id}\{version}");
        set(base.clone(), "", library.description)?;
        set(format!(r"{base}\FLAGS"), "", &format!("{:x}", found.flags))?;
        let help = if library.help.is_empty() { path.rsplit_once('\\')?.0 } else { directories.get(library.help)? };
        set(format!(r"{base}\HELPDIR"), "", help)?;
        let system = if wide { "win64" } else { "win32" };
        set(format!(r"{base}\{:x}\{system}", found.locale), "", path)?;
        for interface in &found.interfaces {
            let key = format!(r"Interface\{}", iid_text(&interface.iid));
            let proxy = if interface.dispatch { "{00020420-0000-0000-C000-000000000046}" } else { "{00020424-0000-0000-C000-000000000046}" };
            set(key.clone(), "", &interface.name)?;
            set(format!(r"{key}\ProxyStubClsid32"), "", proxy)?;
            set(format!(r"{key}\TypeLib"), "", &id)?;
            set(format!(r"{key}\TypeLib"), "Version", &version)?;
        }
    }
    Some(())
}

#[cfg(all(test, not(feature = "host")))]
mod tests {
    use super::super::*;

    /// The folder of the package.
    struct Folder(std::path::PathBuf);

    impl external::Source for Folder {
        fn size(&self, path: &str) -> Option<usize> {
            Some(std::fs::metadata(self.0.join(path)).ok()?.len() as usize)
        }

        fn read(&self, path: &str, at: usize, out: &mut [u8]) -> Option<()> {
            let data = std::fs::read(self.0.join(path)).ok()?;
            out.copy_from_slice(data.get(at..)?.get(..out.len())?);
            Some(())
        }
    }

    #[test]
    #[ignore = "WXE_TEST_TYPELIB_MSI: a package with a TypeLib table and its cabinet beside it"]
    fn registers_the_libraries_of_a_package() {
        let path = std::path::PathBuf::from(std::env::var("WXE_TEST_TYPELIB_MSI").unwrap());
        let db = compound::decode(&std::fs::read(&path).unwrap()).unwrap();
        let pool = strings(&db).unwrap();
        let folder = Folder(path.parent().unwrap().into());
        let payload = external::Payload::open(&db, &pool, folder).expect("media");
        let mut options = options::Options::default();
        options.registry = true;
        options.deferred = true;
        options.immediate = true;
        options.unrelated = true;
        let package = plan_with(&db, &options, |_| Some(payload.inputs())).expect("plan");
        let count = db["!TypeLib"].len() / 20;
        let paths: Vec<_> = package.registry.iter()
            .filter(|v| v.key.contains(r"\TypeLib\{") && v.key.ends_with(r"\win32")).collect();
        println!("{count} libraries, {} files, {} values", package.files.len(), package.registry.len());
        for value in &paths {
            println!("{} {} bytes", value.key, value.data.len());
        }
        assert!(paths.len() >= count);
    }
}
