//! Sources of Java libraries. The language server hands them out under
//! addresses of its own, so they are kept as files to show them.
use alloc::{format, string::String};
use anyos_std::{fs, user_dirs};

use crate::util::path;

const NAME: &str = "studio-java";

/// Whether this file belongs to a library and not to the project.
pub fn holds(file: &str) -> bool {
    let rest = file.strip_prefix("/tmp/user-").and_then(|f| f.split_once('/'));
    rest.and_then(|(_, f)| f.strip_prefix(NAME)).is_some_and(|f| f.starts_with('/'))
}

/// "jdt://contents/java.base/java.util/List.class?=..." is java.util/List.java.
fn place(address: &str) -> Option<(String, String)> {
    let contents = address.strip_prefix("jdt://contents/")?.split('?').next()?;
    let (before, class) = contents.rsplit_once('/')?;
    let package = before.rsplit('/').next()?;
    let class = class.strip_suffix(".class").or_else(|| class.strip_suffix(".java"))?;
    let good = |name: &str| !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| c.is_alphanumeric() || "._-$".contains(c));
    let class = class.replace("%24", "$");
    (good(package) && good(&class)).then(|| (package.into(), format!("{class}.java")))
}

/// Keeps the source and tells where. Err if no folder is safe from other
/// accounts, None if the address names nothing.
pub fn store(address: &str, text: &str) -> Result<Option<String>, ()> {
    let Some((package, name)) = place(address) else { return Ok(None) };
    let top = path::join(&user_dirs::private_temp().ok_or(())?, NAME);
    let folder = path::join(&top, &package);
    for folder in [&top, &folder] {
        if !path::exists(folder) {
            fs::mkdir(folder);
        }
    }
    let file = path::join(&folder, &name);
    Ok(fs::write_bytes(&file, text.as_bytes()).is_ok().then_some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_place() {
        let list = "jdt://contents/java.base/java.util/List.class?=app/%5C/opt";
        assert_eq!(place(list), Some(("java.util".into(), "List.java".into())));
        assert_eq!(place("jdt://contents/a.jar/x/Map%24Entry.class?=a").unwrap().1, "Map$Entry.java");
        assert_eq!(place("jdt://contents/a.jar/../x.class"), None);
        assert_eq!(place("file:///a/b.class"), None);
        let own = format!("/tmp/user-1000/{NAME}");
        assert!(holds(&format!("{own}/a/B.java")) && !holds(&format!("{own}x/B.java")) && !holds("/a/B.java"));
    }
}
