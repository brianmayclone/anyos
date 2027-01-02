//! Where the question for rights says that an app comes from.
//! rustc --edition 2021 --test tests/permdialog.rs
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;

pub mod ipc {
    pub fn pipe_close(_: u32) {}
}
pub mod process {
    pub fn exit(_: u32) -> ! {
        unreachable!()
    }
}
pub mod i18n {
    pub fn t(text: &str) -> &str {
        text
    }
    pub fn tf(text: &str, args: &[&str]) -> String {
        text.replacen("{}", args[0], 1)
    }
}
#[path = "../system/compositor/permdialog/src/render.rs"]
mod render;
use render::shorten;

fn origin(bundle: &str, own: Option<&str>) -> Option<String> {
    render::origin(bundle, own, 1000, |text| text.chars().count() as u32)
}

const HOME: Option<&str> = Some("/Users/anna");

#[test]
fn apps_of_everybody_need_no_note() {
    assert_eq!(origin("/Applications/Paint.app/Paint", HOME), None);
    assert_eq!(origin("/System/settings", HOME), None);
}

#[test]
fn apps_of_the_user_name_their_folder() {
    let note = origin("/Users/anna/Applications/Librera FD.app", HOME).unwrap();
    assert_eq!(note, "Only for your account, in /Users/anna/Applications");
}

#[test]
fn own_desktop_names_the_launch_folder_for_bundle_and_executable() {
    for path in ["/Users/anna/Desktop/Paint.app", "/Users/anna/Desktop/Paint.app/Paint"] {
        assert_eq!(origin(path, HOME).as_deref(), Some("Started from /Users/anna/Desktop"));
    }
}

#[test]
fn app_suffix_inside_a_directory_name_keeps_the_launch_folder_and_icon() {
    let bundle = "/Users/anna/Desktop/Old.apps/Paint.app";
    for path in [bundle, "/Users/anna/Desktop/Old.apps/Paint.app/Paint"] {
        assert_eq!(render::foreign_folder(path), Some("/Users/anna/Desktop/Old.apps"));
        assert_eq!(render::icon_path(path), format!("{bundle}/Icon.ico"));
    }
}

#[test]
fn desktop_note_requires_an_exact_match_with_the_current_home() {
    for (folder, home) in [
        ("/Users/annabel/Desktop", HOME),
        ("/Users/anna/Desktop2", HOME),
        ("/Users/anna/Desktop/Old", HOME),
        ("/Users/anna/Desktop", None),
        ("/Users/anna/Desktop", Some("")),
    ] {
        let bundle = format!("{folder}/Paint.app");
        assert_eq!(origin(&bundle, home).unwrap(), format!("Not installed, started from {folder}"));
    }
}

#[test]
fn everything_else_is_named() {
    for (bundle, folder) in [
        ("/Users/anna/Downloads/Paint.app/Paint", "/Users/anna/Downloads"),
        ("/Users/anna/Applications/Old/Paint.app", "/Users/anna/Applications/Old"),
        ("/Users/annabel/Applications/Paint.app", "/Users/annabel/Applications"),
        ("/Users/anna2/Applications/Paint.app", "/Users/anna2/Applications"),
        ("/media/stick/Applications/Paint.app", "/media/stick/Applications"),
    ] {
        assert_eq!(origin(bundle, HOME).unwrap(), format!("Not installed, started from {folder}"));
    }
    // Without a home folder nothing belongs to the account.
    assert!(origin("/Applications2/Paint.app", None).unwrap().starts_with("Not installed"));
    assert!(origin("/Applications2/Paint.app", Some("")).unwrap().starts_with("Not installed"));
}

#[test]
fn a_long_note_gives_the_folder_its_own_line() {
    let measure = |text: &str| text.chars().count() as u32;
    let note = |bundle: &str| render::origin(bundle, HOME, 40, measure).unwrap();
    assert_eq!(note("/Users/anna/My Apps/Paint.app"), "Not installed, started from\n/Users/anna/My Apps");
    let long = note("/Users/anna/A folder with a really long name/Paint.app");
    assert!(long.lines().count() == 2 && long.contains('…') && long.lines().all(|line| measure(line) <= 40), "{long}");
}

#[test]
fn long_folders_keep_both_ends() {
    let measure = |text: &str| text.chars().count() as u32;
    assert_eq!(shorten("/Users/anna/Downloads", 21, measure), "/Users/anna/Downloads");
    assert_eq!(shorten("/Users/anna/Downloads", 11, measure), "/User…loads");
    assert_eq!(shorten("/Users/jürgen-ärger-übermut/Applications", 19, measure).chars().count(), 19);
    assert!(shorten("/Users/anna", 0, measure).chars().count() <= 3);
}
