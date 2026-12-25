//! Sources of Java libraries. The language server hands them out under
//! addresses of its own, so they are kept as files to show them.
use alloc::{format, string::String};
use anyos_std::fs;

use super::workspace::LINUX;
use crate::util::path;

const FOLDER: &str = "/tmp/anyos-studio-java";

/// Whether this file belongs to a library and not to the project.
pub fn holds(file: &str) -> bool {
    file.strip_prefix(LINUX).and_then(|f| f.strip_prefix(FOLDER)).is_some_and(|f| f.starts_with('/'))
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

/// Keeps the source and tells where.
pub fn store(address: &str, text: &str) -> Option<String> {
    let (package, name) = place(address)?;
    let top = format!("{LINUX}{FOLDER}");
    let folder = path::join(&top, &package);
    for folder in [&top, &folder] {
        if !path::exists(folder) {
            fs::mkdir(folder);
        }
    }
    let file = path::join(&folder, &name);
    fs::write_bytes(&file, text.as_bytes()).ok()?;
    Some(file)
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
        assert!(holds(&format!("{LINUX}{FOLDER}/a/B.java")) && !holds(&format!("{LINUX}{FOLDER}x/B.java")) && !holds("/a/B.java"));
    }
}
