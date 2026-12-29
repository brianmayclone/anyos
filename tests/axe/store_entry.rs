//! Host tests for the Store's Android shortcut check.
#[path = "../../bin/axe/src/store_entry.rs"]
mod entry;

const META: &str = "id=org.anyos.axe.example.app\nname=Test\nexec=Launch\nversion=1\ncapabilities=audio,camera\naxe_package=example.app\n";

#[test]
fn either_identifier_requires_validation() {
    assert!(entry::claims(META, "example.app"));
    assert!(!entry::claims(META, "example.app.extra"));
    assert!(!entry::claims(META, "example"));
    for field in ["axe_package=example.app", "id=org.anyos.axe.example.app"] {
        let wrong = META.replace(field, "axe_package=other.app");
        assert!(entry::claims(&wrong, "example.app"));
        assert!(entry::rights(&wrong, META).is_none());
    }
}

#[test]
fn older_rights_are_distinct_from_files() {
    let with_files = format!("{META}opens=.txt .pdf\n");
    assert_eq!(entry::rights(&with_files, META), Some("capabilities=audio,camera"));
    let old = with_files.replace("capabilities=audio,camera", entry::PREVIOUS);
    assert_eq!(entry::rights(&old, META), Some(entry::PREVIOUS));
}

#[test]
fn no_other_executable_or_extra_fields() {
    assert!(entry::rights(&META.replace("audio,camera", "display"), META).is_none());
    for suffix in ["exec=Other", "capabilities=audio", "axe_package=example.app", "opens=.txt\nid=other"] {
        assert!(entry::rights(&format!("{META}{suffix}\n"), META).is_none());
    }
    for field in ["exec=Launch", "name=Test", "capabilities=audio,camera", "version=1"] {
        assert!(entry::rights(&META.replace(field, ""), META).is_none());
    }
}

#[test]
fn same_title_requires_a_distinct_unambiguous_owner() {
    assert!(entry::other_app("id=org.example.editor\nexec=Editor", "example.app"));
    assert!(entry::other_app(META, "example.other"));
    assert!(!entry::other_app(META, "example.app"));
    for text in [
        "", "id=other", "exec=Launch", "id=other\nid=second\nexec=Launch",
        "id=org.anyos.axe.other\nexec=Launch\naxe_package=third",
        "id=other\nexec=Launch\naxe_package=example.app",
    ] {
        assert!(!entry::other_app(text, "example.app"));
    }
}
