//! rustc --edition 2021 --test tests/finder_archive_name.rs
extern crate self as anyos_std;
pub use std::{format, string::String};

#[path = "../system/compositor/finder/src/archive_name.rs"]
mod archive_name;
use archive_name::{candidates, folder_name, is_archive};

#[test]
fn the_folder_has_the_name_of_the_archive() {
    for (archive, folder) in [("Fotos.zip", "Fotos"), ("Tool 2.1.ZIP", "Tool 2.1"), ("a.tar.zip", "a.tar"), (".hidden.zip", ".hidden")] {
        assert_eq!(folder_name(archive), Some(folder));
    }
}

#[test]
fn other_files_and_names_that_leave_the_folder_are_no_archives() {
    for name in ["zip", ".zip", "..zip", "...zip", "a.zip.txt", "a.7z", "zip.", ""] {
        assert!(!is_archive(name), "{name}");
    }
}

#[test]
fn a_taken_name_gets_a_number_after_its_version() {
    assert_eq!(candidates("Tool 2.1").take(3).collect::<Vec<_>>(), ["Tool 2.1", "Tool 2.1 2", "Tool 2.1 3"]);
    assert_eq!(candidates("a").count(), 999);
}
