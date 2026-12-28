// SPDX-License-Identifier: MIT
//! The path of a program that is started, see `fs::path::of_program`.
#![allow(dead_code)]
extern crate alloc;
#[path = "../kernel/src/fs/path.rs"]
mod path;

#[test]
fn a_program_is_found_through_dots() {
    for (given, starts) in [
        ("/System/bin/ls", "/System/bin/ls"),
        ("/System/bin/../bin/ls", "/System/bin/ls"),
        ("/System/./bin//ls", "/System/bin/ls"),
        ("/../System/bin/ls", "/System/bin/ls"),
        ("/Applications/Mail/../Surf.app/.", "/Applications/Surf.app"),
        ("/Applications/Surf.app/", "/Applications/Surf.app"),
        ("/home/.tools/run", "/home/.tools/run"),
    ] {
        assert_eq!(path::of_program(given), starts, "{given}");
    }
}

#[test]
fn a_name_without_a_folder_is_not_searched_in_the_current_one() {
    for name in ["ls", "../ls", "./ls", ""] {
        assert_eq!(path::of_program(name), name);
    }
}
