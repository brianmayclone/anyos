//! rustc --edition 2021 --test tests/compat/store.rs -o /tmp/store-test
extern crate alloc;
// The Store names its source list as a crate.
extern crate self as libaxe;
#[path = "../../libs/libaxe/src/source.rs"]
mod axe_source;
pub use axe_source::{shared_icon, source, UPSTREAM};
#[path = "../../apps/store/src/catalog.rs"]
mod catalog;
#[path = "../../apps/store/src/categories.rs"]
mod categories;
#[path = "../../apps/store/src/native.rs"]
mod native;
#[path = "../../apps/store/src/identity.rs"]
mod identity;
#[path = "../../apps/store/src/layout.rs"]
mod layout;
#[path = "../../apps/store/src/metadata.rs"]
mod metadata;
#[path = "../../apps/store/src/grouping.rs"]
mod grouping;
#[path = "../../apps/store/src/reason.rs"]
mod reason;
#[path = "../../apps/store/src/vendor.rs"]
mod vendor;
#[path = "../../apps/store/src/source.rs"]
mod source;

// Test fixtures only. The Store reads these files at runtime.
const TESTED: &str = include_str!("../../apps/store/catalog.tsv");
const DEBIAN: &str = include_str!("../../apps/store/debian.tsv");

/// Files with one entry per line, so no parser is needed.
#[test]
fn every_description_is_translated() {
    for (language, texts) in [
        ("de", include_str!("../../sysroot/System/translations/de.json")),
        ("fr", include_str!("../../sysroot/System/translations/fr.json")),
        ("it", include_str!("../../sysroot/System/translations/it.json")),
    ] {
        let linux = TESTED.lines().skip(1).filter_map(|row| row.split('\t').nth(4));
        let mac = include_str!("../../libs/libmxecore/catalog.tsv")
            .lines()
            .filter(|row| !row.starts_with('#'))
            .filter_map(|row| row.split('\t').nth(10));
        let winget = include_str!("../../libs/libmsstore/winget/catalog.tsv")
            .lines()
            .map(|row| row.rsplit_once('\t').unwrap().1);
        for text in linux.chain(mac).chain(winget).filter(|text| !text.is_empty()) {
            assert!(texts.contains(&format!("\"{text}\": ")), "{language}: {text}");
        }
    }
}

#[test]
fn validate_debian_before_replacing_cache() {
    assert!(catalog::valid_debian(DEBIAN));
    for broken in [
        "",
        "vlc\tVLC\tvideo",
        "sh;id\tShell\tutils\n",
        "vlc\tVLC\tvideo\tcmd\n",
        "vlc\tVLC\tvideo\nvlc\tVLC\tvideo\n",
        "vlc\tVLC\0\tvideo\n",
        "vlc\tVLC\t../../etc\n",
    ] {
        assert!(!catalog::valid_debian(broken));
    }
    assert!(!catalog::valid_debian(&DEBIAN.repeat(3)));
}

#[test]
fn names_come_before_descriptions() {
    let rank = |title| catalog::rank(title, "", "teams");
    assert!(rank("Teams") < rank("Teams for Linux"));
    assert!(rank("Teams for Linux") < rank("Microsoft Teams (Web)"));
    assert!(rank("Microsoft Teams (Web)") < rank("Steamship"));
    assert!(rank("Steamship") < rank("Bibledit"));
    assert!(catalog::rank("Visual Studio Code", "vscode", "vscode") < rank("Bibledit"));
    assert_eq!(catalog::rank("Übersicht", "", "über"), 1);
}

#[test]
fn empty_install_can_load_both_feeds() {
    assert!(catalog::merge("", None).is_empty());
    let known = catalog::merge("", Some(TESTED));
    assert!(known.iter().any(|entry| entry.id == "blender"));
    assert!(catalog::search_debian(DEBIAN, &known, "").len() > 1500);
    assert!(catalog::search_debian(DEBIAN, &known, "blender").is_empty());
}

#[test]
fn versioned_sources_are_data_only() {
    for name in ["catalog.tsv", "debian.tsv"] {
        let github = source::source("# no origin configured\n").unwrap();
        assert!(github
            .url("1.2.3", name, false)
            .unwrap()
            .ends_with(&format!("/v1.2.3/apps/store/{name}")));
        assert!(github
            .url("1.2.3", name, true)
            .unwrap()
            .ends_with(&format!("/main/apps/store/{name}")));
        let mirror = source::source("https://store.example.org/data/\n").unwrap();
        assert_eq!(
            mirror.url("1.2.3", name, false).unwrap(),
            format!("https://store.example.org/data/v1.2.3/{name}")
        );
        assert!(mirror.url("1.2.3", name, true).is_none());
    }
    for bad in [
        "http://example.org",
        "https://",
        "https://example.org --help",
        "https://user@host",
        "https://host/../etc",
        "https://host/query?a=b",
        "https://host\nhttps://second",
        "https://host/$(id)",
    ] {
        assert!(source::source(bad).is_none());
    }
}

#[path = "../../apps/store/src/android.rs"]
mod android;
#[path = "../../apps/store/src/progress.rs"]
mod progress;

#[test]
fn desktop_companions_are_local_package_names() {
    let mut pairs = std::collections::BTreeSet::new();
    for line in include_str!("../../apps/store/debian-companions.tsv").lines() {
        let (app, companion) = line.split_once('\t').unwrap();
        assert!(catalog::valid_package(app) && catalog::valid_package(companion));
        assert!(app != companion && pairs.insert((app, companion)));
        let entries = catalog::search_debian(DEBIAN, &[], app);
        let command = entries[0].command().unwrap();
        assert!(command.split_ascii_whitespace().any(|id| id == companion));
    }
    // A feed's display name must not authorize installing a companion.
    let other = catalog::search_debian("example\tXBoard\tgames\n", &[], "example");
    assert_eq!(other[0].command().as_deref(), Some("lxe apt install -y example"));
}

#[test]
fn remove_what_was_installed() {
    let find = |id: &str| {
        let known = catalog::merge(TESTED, None);
        known.iter().find(|app| app.id == id).unwrap().remove_command()
    };
    for id in ["chatgpt", "claude-desktop", "claude-code", "code", "slack-desktop"] {
        assert_eq!(find(id).unwrap(), format!("lxe desktop-remove {id}"));
    }
    assert_eq!(find("gimp").unwrap(), "lxe apt remove -y gimp");
    assert_eq!(find("blender").unwrap(), "lxe apt remove -y blender python3-numpy");
    let suite = find("libreoffice").unwrap();
    assert!(suite.starts_with("lxe apt remove -y libreoffice-core ") && suite.len() < 240);
    for id in ["teams-web", "google-chrome-stable", "geekbench", "mosaic"] {
        assert!(find(id).is_none(), "{id}");
    }
    let vlc = catalog::search_debian(DEBIAN, &[], "vlc");
    let vlc = vlc.iter().find(|app| app.id == "vlc").unwrap();
    assert_eq!(vlc.remove_command().unwrap(), "lxe apt remove -y vlc");
}

#[path = "../../apps/store/src/android.rs"]
mod bundled_android;

/// One damaged row would hide the whole list that comes with the system.
#[test]
fn the_bundled_android_list_is_complete() {
    let list = include_str!("../../apps/store/android.tsv");
    let apps = bundled_android::parse(list).expect("every row is valid");
    assert_eq!(apps.len(), list.lines().count());
    assert!(apps.len() > 5000 && apps.iter().all(|app| !app.4));
    let icons = include_str!("../../apps/store/android-icons.tsv");
    let known = icons.lines().filter_map(bundled_android::icon).count();
    assert!(known * 100 > icons.lines().count() * 95, "{known} usable icons");
}

/// The icon stays the same when a program gets installed.
#[test]
fn vendor_icons_are_the_same_after_the_installation() {
    let store = include_str!("../../apps/store/vendor-icons.tsv");
    let linux = include_str!("../../libs/liblxecore/src/vendor_icon.rs");
    for id in ["claude-code", "teams-web"] {
        let row = store.lines().find(|line| line.starts_with(&format!("{id}\t"))).unwrap();
        let [_, size, digest, url] = row.split('\t').collect::<Vec<_>>()[..] else { panic!("{row}") };
        for value in [format!("size: {size},"), format!("digest: \"{digest}\""), format!("url: \"{url}\"")] {
            assert!(linux.contains(&value), "{id}: {value}");
        }
    }
}

/// Every choice names a package of the list and one of its own icons.
#[test]
fn icons_of_packages_with_several_programs() {
    let packages: Vec<&str> = DEBIAN.lines().filter_map(|line| line.split('\t').next()).collect();
    for line in include_str!("../../apps/store/debian-icons.tsv").lines() {
        let (package, icon) = line.split_once('\t').unwrap();
        assert!(packages.contains(&package), "{package}");
        assert!(icon.starts_with(&format!("{package}_")) && icon.ends_with(".png"), "{icon}");
    }
}

#[test]
fn linux_retry_matches_the_install_action() {
    let get = reason::linux_install(reason::NOT_APPROVED, false, false);
    let update = reason::linux_install(reason::NOT_APPROVED, false, true);
    let local = reason::linux_install(reason::NOT_APPROVED, true, false);
    assert!(get.contains("Get"));
    assert!(update.contains("Update") && !update.contains("Get"));
    assert!(reason::approval_missing(update));
    assert_eq!(reason::linux_install(reason::NOT_APPROVED, true, true), local);
    assert!(local.contains("file") && !local.contains("Get"));
    assert_eq!(reason::linux_install("Other", true, true), "Other");
    for dictionary in [
        include_str!("../../sysroot/System/translations/de.json"),
        include_str!("../../sysroot/System/translations/fr.json"),
        include_str!("../../sysroot/System/translations/it.json"),
        include_str!("../../sysroot/System/translations/gsw.json"),
        include_str!("../../sysroot/System/translations/es.json"),
        include_str!("../../sysroot/System/translations/pl.json"),
    ] {
        for key in [get, local, update] {
            assert!(dictionary.contains(&format!("\"{key}\": ")));
        }
    }
}

#[test]
fn windows_status_messages_are_translated() {
    for (language, dictionary) in [
        ("de", include_str!("../../sysroot/System/translations/de.json")),
        ("fr", include_str!("../../sysroot/System/translations/fr.json")),
        ("it", include_str!("../../sysroot/System/translations/it.json")),
    ] {
        for error in [
            "Installation cancelled", "Administrator approval required", "Restart required",
            "Invalid MSI checksum", "Installer checksum mismatch", "Download failed",
            "Cannot save download", "Already installed", "Application bundle not found",
            "Windows installer failed", "Other",
        ] {
            for removing in [true, false] {
                let key = reason::windows(error, removing);
                assert!(dictionary.contains(&format!("\"{key}\": ")), "{language}: {key}");
            }
        }
        assert!(dictionary.contains("\"The app opened a window. We did not test its features.\": "));
        assert!(dictionary.contains("\"Searches start on this device. Clicking “Search Microsoft Store” sends your search term to Microsoft and searches the German catalog.\": "));
        assert!(dictionary.contains("\"Removal cancelled\": "));
    }
}
