//! Associate a desktop bundle with its owning apkg package. The displayed
//! title never establishes ownership or permission to remove another app.
use alloc::{string::String, vec::Vec};

#[derive(Clone)]
pub struct InstalledEntry {
    pub name: String,
    pub version: String,
    pub bundles: Vec<String>,
}

pub fn owner<'a>(installed: &'a [InstalledEntry], path: &str) -> Option<&'a str> {
    let mut list = installed
        .iter()
        .filter(|row| row.bundles.iter().any(|file| file == path));
    let found = list.next()?;
    list.next().is_none().then_some(found.name.as_str())
}

/// Only shipped bundles with a known identifier and location can stand in for
/// an index entry before apkg has an ownership record.
pub fn shipped(id: Option<&str>, path: &str) -> Option<&'static str> {
    match (id?, path) {
        ("com.anyos.surf", "/Applications/Surf.app") => Some("surf"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_title_other_publisher_has_no_package_actions() {
        let path = "/Applications/First/Editor.app";
        let other = "/Applications/Second/Editor.app";
        let mut installed = alloc::vec![InstalledEntry {
            name: "Editor".into(),
            version: "1".into(),
            bundles: alloc::vec![path.into()],
        }];
        assert_eq!(owner(&installed, path), Some("Editor"));
        assert_eq!(owner(&installed, other), None);
        installed.push(installed[0].clone());
        assert_eq!(owner(&installed, path), None);
        assert_eq!(
            shipped(Some("com.other.surf"), "/Applications/Surf.app"),
            None
        );
    }
}
