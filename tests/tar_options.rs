// SPDX-License-Identifier: MIT
// rustc --edition 2021 --test
extern crate alloc;

#[path = "../bin/tar/src/options.rs"]
mod options;
use options::with_dash;

#[test]
fn the_dash_may_be_missing() {
    assert_eq!(with_dash("xzf a.tar.gz"), "-xzf a.tar.gz");
    assert_eq!(with_dash(" cf a.tar folder"), "-cf a.tar folder");
    assert_eq!(with_dash("tf 'my file.tar'"), "-tf 'my file.tar'");
}

#[test]
fn everything_else_stays() {
    for raw in ["-xzf a.tar.gz", "--help", "", "file.tar", "zf a.tar", "-C /x -xf a.tar"] {
        assert_eq!(with_dash(raw), raw);
    }
}
