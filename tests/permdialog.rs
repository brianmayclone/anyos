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
use render::origin;

const HOME: Option<&str> = Some("/Users/anna");

#[test]
fn apps_of_everybody_need_no_note() {
    assert_eq!(origin("/Applications/Paint.app/Paint", HOME), None);
    assert_eq!(origin("/System/settings", HOME), None);
}

#[test]
fn apps_of_the_user_are_installed() {
    let note = origin("/Users/anna/Applications/Librera FD.app", HOME).unwrap();
    assert_eq!(note, "Installed only for your account");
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
    // Without a home folder nothing counts as installed for the user.
    assert!(origin("/Applications2/Paint.app", None).unwrap().starts_with("Not installed"));
    assert!(origin("/Applications2/Paint.app", Some("")).unwrap().starts_with("Not installed"));
}
