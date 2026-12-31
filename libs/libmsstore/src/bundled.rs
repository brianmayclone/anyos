//! Selected x64 WinGet manifests. See winget/README.md for the source and schema.
use crate::{valid_installer, Installer, Product};
use alloc::vec::Vec;

const CATALOG: &str = include_str!("../winget/catalog.tsv");

/// The offline catalog works independently of the online search service.
pub fn bundled() -> Vec<Product> {
    CATALOG.lines().filter_map(product).collect()
}

fn product(line: &str) -> Option<Product> {
    let fields = line.split('\t').collect::<Vec<_>>();
    let &[id, version, name, publisher, license, website, url, sha256, kind, scope, silent, category, description] =
        fields.as_slice()
    else {
        return None;
    };
    let installer = Installer {
        url: url.into(),
        sha256: sha256.into(),
        kind: kind.into(),
        arch: "x64".into(),
        scope: scope.into(),
        silent: silent.into(),
        ..Installer::default()
    };
    Some(Product {
        id: id.into(),
        source: "winget".into(),
        name: name.into(),
        publisher: publisher.into(),
        description: description.into(),
        license: license.into(),
        version: version.into(),
        website: website.into(),
        category: category.into(),
        installer: valid_installer(&installer).then_some(installer),
        ..Product::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_has_six_distinct_verified_entries() {
        let products = bundled();
        assert_eq!(products.len(), CATALOG.lines().count());
        assert_eq!(products.len(), 6);
        for (index, item) in products.iter().enumerate() {
            assert_eq!(item.source, "winget");
            assert!(item.id.contains('.'));
            assert!(!products[..index].iter().any(|other| other.id == item.id));
            assert!(item.website.starts_with("https://"));
            assert!(!item.name.is_empty() && !item.publisher.is_empty());
            assert!(!item.version.is_empty() && !item.license.is_empty());
            assert!(!item.category.is_empty() && !item.description.is_empty());
            let setup = item.installer.as_ref().expect(&item.id);
            assert_eq!(setup.arch, "x64");
            assert!(valid_installer(setup));
        }
    }

    #[test]
    fn invalid_digest_never_produces_an_installable_entry() {
        let first = CATALOG.lines().next().unwrap();
        let digest = first.split('\t').nth(7).unwrap();
        let invalid = first.replace(digest, "missing");
        let entry = product(&invalid).unwrap();
        assert_eq!(entry.id, "7zip.7zip");
        assert!(entry.installer.is_none());
        assert!(product("truncated").is_none());
    }
}
