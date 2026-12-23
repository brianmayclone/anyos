//! rustc +stable --edition 2021 --crate-type rlib --crate-name libaxe -o /tmp/liblibaxe.rlib libs/libaxe/src/source.rs
//! rustc +stable --edition 2021 --test tests/compat/store.rs --extern libaxe=/tmp/liblibaxe.rlib -o /tmp/store-test
extern crate alloc;
#[path = "../../apps/store/src/catalog.rs"]
mod catalog;
#[path = "../../apps/store/src/source.rs"]
mod source;

// Test fixtures only. The Store reads these files at runtime.
const TESTED: &str = include_str!("../../apps/store/catalog.tsv");
const DEBIAN: &str = include_str!("../../apps/store/debian.tsv");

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
fn only_apps_unpacked_by_lxe_can_be_removed() {
    let known = catalog::merge(TESTED, None);
    let mut count = 0;
    for app in &known {
        if let Some(command) = app.remove_command() {
            assert_eq!(command, format!("lxe desktop-remove {}", app.id));
            assert_eq!(app.command().unwrap(), format!("lxe desktop-install {}", app.id));
            count += 1;
        }
    }
    assert_eq!(count, 5);
}
