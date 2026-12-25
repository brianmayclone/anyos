//! Free app catalogs in the F-Droid format. The signing certificate of each
//! one is fixed here and was compared with the page of its project. Neither a
//! catalog nor a file on disk can add a source or change an address.
pub struct Source {
    /// Short name in the lists for the App Store and in file names.
    pub key: &'static str,
    pub name: &'static str,
    pub base: &'static str,
    /// SHA-256 of the certificate that signs the catalog.
    pub signer: &'static str,
}

/// In order of preference: an app comes from the first source that has it.
pub const SOURCES: [Source; 5] = [
    Source {
        key: "fdroid",
        name: "F-Droid",
        base: "https://f-droid.org/repo",
        signer: "43238d512c1e5eb2d6569f4a3afbf5523418b82e0a3ed1552770abb9a9c9ccab",
    },
    Source {
        key: "izzy",
        name: "IzzyOnDroid",
        base: "https://apt.izzysoft.de/fdroid/repo",
        signer: "3bf0d6abfeae2f401707b6d966be743bf0eee49c2561b9ba39073711f628937a",
    },
    Source {
        key: "guardian",
        name: "Guardian Project",
        base: "https://guardianproject.info/fdroid/repo",
        signer: "b7c2eefd8dac7806af67dfcd92eb18126bc08312a7f2d6f3862e46013c7a6135",
    },
    Source {
        key: "kde",
        name: "KDE",
        base: "https://cdn.kde.org/android/stable-releases/fdroid/repo",
        signer: "13784ba6c80ff4e2181e55c56f961eed5844cea16870d3b38d58780b85e1158f",
    },
    Source {
        key: "molly",
        name: "Molly",
        base: "https://molly.im/fdroid/foss/fdroid/repo",
        signer: "5198daef37fc23c14d5ee32305b2af45787bd7df2034de33ad302bdb3446df74",
    },
];

/// Releases that a project publishes itself, pinned in AXE.
pub const UPSTREAM: &str = "upstream";

pub fn source(key: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.key == key)
}

/// Icons that a source takes from the package itself share one folder:
/// `/icons/<id>.<version code>.png`.
pub fn shared_icon(path: &str, id: &str) -> bool {
    path.strip_prefix("/icons/")
        .and_then(|name| name.strip_prefix(id)?.strip_prefix('.')?.strip_suffix(".png"))
        .is_some_and(|code| !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()))
}
