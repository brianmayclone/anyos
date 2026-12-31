//! Which names of files are translated: rustc --test tests/shown_names.rs
extern crate alloc;
#[path = "../libs/stdlib/src/names.rs"]
mod names;
use names::{key, sort_key};

#[test]
fn programs_and_folders_of_the_system() {
    assert_eq!(key("/Applications", "Calculator.app"), Some("Calculator"));
    assert_eq!(key("/Applications/Management/", "Service Manager.app"), Some("Service Manager"));
    assert_eq!(key("/Applications", "anysonar.app"), Some("anySonar"));
    assert_eq!(key("/Applications/Management", "LXE Manager.app"), Some("Linux Manager"));
    assert_eq!(key("/Applications/Management", "LXE Shell.app"), Some("Linux Shell"));
    assert_eq!(key("/", "Applications"), Some("Applications"));
    assert_eq!(key("", "Users"), Some("Users"));
    assert_eq!(key("/Applications", "Management"), Some("Management"));
    assert_eq!(key("/Users/anna", "Documents"), Some("Documents"));
}

#[test]
fn names_of_the_user_stay() {
    assert_eq!(key("/Users/anna/Documents", "Desktop"), None);
    assert_eq!(key("/Users/anna", "Calculator.app"), None);
    assert_eq!(key("/Users/anna/Applications", "LXE Shell.app"), None);
    assert_eq!(key("/Applications", "LXE Shell.app"), Some("LXE Shell"));
    assert_eq!(key("/Applications/Management", "LXE Shell"), None);
    assert_eq!(key("/Users", "Music"), None);
    assert_eq!(key("/mnt/usb", "Applications"), None);
    assert_eq!(key("/ApplicationsOld", "Calculator.app"), None);
    assert_eq!(key("/", "boot"), None);
}

#[test]
fn order_ignores_case_and_accents() {
    let mut names = ["Uhr", "Über anyOS", "anyMail", "AVM", "Zeichnen", "Übersicht", "App Store"];
    names.sort_by_key(|n| sort_key(n));
    assert_eq!(names, ["anyMail", "App Store", "AVM", "Über anyOS", "Übersicht", "Uhr", "Zeichnen"]);
}
