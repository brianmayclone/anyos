//! rustc --edition 2021 -Awarnings --crate-type rlib -O libs/libregex/src/lib.rs -o build/liblibregex.rlib
//! rustc --edition 2021 --test --extern libregex=build/liblibregex.rlib tests/grep_pattern.rs -o build/grep-pattern
//! The patterns of grep in anyOS. Every case is also given to the grep of
//! the build computer, so the expected results are not only our own opinion.
extern crate self as anyos_std;
pub use std::{format, string::String, vec::Vec};
#[path = "../bin/grep/src/pattern.rs"]
mod pattern;
use pattern::{Options, Pattern, Syntax};
use std::io::Write;
use std::process::{Command, Stdio};

const LINES: &[&str] = &[
    "", "abc", "ABC", "a|b", "xa+y", "aab", "ab", "abab", "ababab", "a.c", "axc", "word", "sword", "words", "a word here",
    "x*y", "*", "a{2}", "aa", "aaa", "aaaa", "[x]", "]", "a\\b", "-", "^a", "a$", "a$b", "(a)", "()", "a?", "foo bar", "foo  bar", "tab\there",
    "12", "x1y", "_a", "A-z", "GET /a/b?c=1", "end.", "Größe", "über", "aXbXa", "abba", "compositor/gpu", "login",
];

/// The lines that fit, or none when the pattern is refused
fn ours(pattern: &str, syntax: Syntax, options: Options) -> Option<Vec<&'static str>> {
    let pattern = Pattern::new(pattern, syntax, options).ok()?;
    Some(LINES.iter().copied().filter(|line| pattern.matches(line.as_bytes())).collect())
}

fn theirs(pattern: &str, flags: &str) -> Option<Vec<String>> {
    let mut grep = Command::new("grep")
        .env("LC_ALL", "C.UTF-8")
        .args([flags, "-e", pattern])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // A refused pattern ends grep before it reads.
    let _ = grep.stdin.take().unwrap().write_all((LINES.join("\n") + "\n").as_bytes());
    let output = grep.wait_with_output().unwrap();
    (output.status.code() != Some(2)).then(|| String::from_utf8(output.stdout).unwrap().lines().map(String::from).collect())
}

fn same(pattern: &str) {
    let plain = Options::default();
    let ways = [
        ("", plain),
        ("i", Options { ignore_case: true, ..plain }),
        ("w", Options { whole_word: true, ..plain }),
        ("x", Options { whole_line: true, ..plain }),
    ];
    for (letter, syntax) in [("G", Syntax::Basic), ("E", Syntax::Extended), ("F", Syntax::Fixed)] {
        for (more, options) in ways {
            let flags = format!("-{letter}{more}");
            let theirs = theirs(pattern, &flags);
            let ours = ours(pattern, syntax, options);
            assert_eq!(ours.map(|l| l.iter().map(|l| l.to_string()).collect::<Vec<_>>()), theirs, "grep {flags} '{pattern}'");
        }
    }
}

#[test]
fn alternatives() {
    ["compositor|login", "compositor\\|login", "a|b", "a\\|b", "(ab|x)c", "\\(ab\\|x\\)c"].into_iter().for_each(same);
}

#[test]
fn repetitions() {
    ["a*", "xa*y", "a+", "a\\+", "a?b", "a{2}", "a\\{2\\}", "a{2,}", "^a{2,3}$", "^a\\{2,3\\}$", "^(ab)+$", "^\\(ab\\)*$",
     "*", "^*", "x*y", "a**", "^(ab){2}$", "^(a{2})*$", "^a{,2}$", "[ab]*c"].into_iter().for_each(same);
}

#[test]
fn places() {
    ["^a", "a$", "^$", "a^b", "a$b", "^^a", "\\^a", "a\\$", "\\<word", "word\\>", "\\bword\\b", ".", "\\bGr", "\\Bber", "\\<\\w*\\>"].into_iter().for_each(same);
}

#[test]
fn sets() {
    ["[abc]", "[^a]", "[]]", "[^]]", "[a-c]x", "a[.]c", "a[\\]b", "[[:digit:]]", "[[:alpha:]_]", "[[:space:]]", "[[:upper:]]",
     "[[:punct:]]", "[a^]", "[x-]", "\\[x\\]", "[/]"].into_iter().for_each(same);
}

#[test]
fn text_with_signs() {
    ["", "a.c", "a\\.c", "/a/b?c=1", "(a)", "\\(a\\)", "()", "ö", "gr.ße", "\\w\\w\\w", "\\W", "\\s", "\\(a\\)\\(b\\)\\2\\1", "(a)X.X\\1", "a\\\\b"].into_iter().for_each(same);
}

#[test]
fn broken_patterns_are_refused() {
    ["[a", "[[:nothing:]]", "(a", "\\(a", "a\\)", "a\\{x\\}", "a\\"].into_iter().for_each(same);
}
