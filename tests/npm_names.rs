// SPDX-License-Identifier: MIT
//! Which names from a registry npm uses as names of files.
#[path = "../libs/libnode/src/package_names.rs"]
mod package_names;
use package_names::{is_package, is_part};

const NO_FILE: &[&str] = &["", ".", "..", ".bin", "..x", "a/b", "/a", "../a", "../../../x", "a/../../x", "a\\b", "..\\a", "C:a", "a\0", "a\nb"];

#[test]
fn packages_have_one_name_and_perhaps_a_scope() {
    for name in ["left-pad", "@types/node", "lodash.merge", "JSONStream", "a..b", "_x", "@a-b/c.d"] {
        assert!(is_package(name), "{name}");
    }
    for name in NO_FILE {
        assert!(!is_package(name), "{name:?}");
        assert!(!is_package(&format!("@{name}/x")), "@{name:?}/x");
        assert!(!is_package(&format!("@x/{name}")), "@x/{name:?}");
    }
    assert!(!is_package("@scope") && !is_package("@"));
}

#[test]
fn versions_and_commands_are_one_name() {
    for name in ["1.0.0", "2.0.0-beta.1+build.5", "tsc", "node-gyp-build", "@weird"] {
        assert!(is_part(name), "{name}");
    }
    for name in NO_FILE.iter().chain(&["1.0.0/../../x"]) {
        assert!(!is_part(name), "{name:?}");
    }
}
