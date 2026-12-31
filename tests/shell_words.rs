//! rustc --edition 2021 --test tests/shell_words.rs -o build/shell-words
//! What the shells make of a line before they start a program.
#![allow(dead_code)]
extern crate alloc;
pub use std::{format, string::String, vec::Vec};
#[path = "../libs/stdlib/src/shell_line/words.rs"]
mod shell_line;
mod env {
    use std::{cell::RefCell, collections::HashMap};
    thread_local!(static ALL: RefCell<HashMap<String, String>> = RefCell::default());
    pub fn value(name: &str) -> Option<String> {
        ALL.with(|all| all.borrow().get(name).cloned())
    }
    pub fn set(name: &str, value: &str) {
        ALL.with(|all| all.borrow_mut().insert(name.into(), value.into()));
    }
}
mod process {
    pub fn getpid() -> u32 { 42 }
}
#[path = "../libs/stdlib/src/shell"]
mod shell {
    pub mod expand;
    mod arithmetic {
        pub fn eval_arithmetic(_: &str) -> i64 { 7 }
    }
    mod glob {
        pub fn expand_globs_vec(words: Vec<String>, _: &str) -> Vec<String> { words }
        pub fn glob_match(name: &str, pattern: &str) -> bool { name == pattern }
    }
    mod substitution {
        pub fn capture_command_output(command: &str) -> String { format!("<{command}>") }
    }
}
use shell::expand::{expand_args, expand_command};

fn command(line: &str) -> Vec<String> {
    let (command, args) = expand_command(line, "/");
    std::iter::once(command).chain(args).collect()
}

#[test]
fn the_result_of_a_command_in_quotes() {
    env::set("?", "3");
    assert_eq!(expand_args("\"rc $?\" $? '$?' \"$?.\" \"\\$?\" \"a?\"", "/"), ["rc 3", "3", "$?", "3.", "$?", "a?"]);
    env::set("@", "a b");
    assert_eq!(expand_args("\"all: $*\"", "/"), ["all: a b"]);
}

#[test]
fn the_command_comes_from_a_variable() {
    env::set("TOOL", "/tmp/my-tool");
    env::set("CC", "gcc -m64");
    env::set("APP", "/Applications/Font Viewer.app");
    assert_eq!(command("$TOOL -v a"), ["/tmp/my-tool", "-v", "a"]);
    assert_eq!(command("${TOOL}2"), ["/tmp/my-tool2"]);
    assert_eq!(command("$CC x.c"), ["gcc", "-m64", "x.c"]);
    assert_eq!(command("\"$APP\" a.ttf"), ["/Applications/Font Viewer.app", "a.ttf"]);
    assert_eq!(command("$NOTHING"), [""]);
    assert_eq!(command("$NOTHING ls -l"), ["ls", "-l"]);
}

#[test]
fn quoted_commands() {
    assert_eq!(command("ls -l  a"), ["ls", "-l", "a"]);
    assert_eq!(command("\"/Applications/Font Viewer.app\" 'a b.ttf'"), ["/Applications/Font Viewer.app", "a b.ttf"]);
    assert_eq!(command("/a/Font\\ Viewer.app  x"), ["/a/Font Viewer.app", "x"]);
    assert_eq!(command("'it\\' x"), ["it\\", "x"]);
    assert_eq!(command("'$TOOL' x"), ["$TOOL", "x"]);
    assert_eq!(command("Grö'ß e' ä"), ["Größ e", "ä"]);
    assert_eq!(command(""), [""]);
}
