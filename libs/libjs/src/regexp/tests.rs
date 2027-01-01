//! Results that follow from the specification's order of decisions.
use super::*;

/// The match and its groups, separated by `|`. A group without a match is `-`.
fn find(pattern: &str, flags: &str, text: &str) -> String {
    let regex = Regex::new(pattern, flags).unwrap();
    let input = JsStr::from(String::from(text));
    let Some(found) = regex.exec(text, 0) else { return "none".into() };
    let groups: Vec<_> = (0..found.groups.len()).map(|n| found.group(n, &input).unwrap_or("-".into())).collect();
    groups.join("|")
}

#[test]
fn earlier_decisions_can_be_taken_back() {
    for (pattern, text, wanted) in [
        ("^(?:a|ab)*c$", "abc", "abc"),
        ("^(?:a|ab)+$", "abab", "abab"),
        ("^(?:\\w+\\s?)+$", "aa bb cc", "aa bb cc"),
        ("^(\"(?:[^\"\\\\]|\\\\.)*\"|\\w+)=(\\d+)$", "\"a\\\"b\"=12", "\"a\\\"b\"=12|\"a\\\"b\"|12"),
        ("(.*?)a(?!(a+)b\\2c)\\2(.*)", "baaabaac", "baaabaac|ba|-|abaac"),
        ("(?=(a+))a*b\\1", "baaabac", "aba|a"),
        ("(?:a*?)*?b", "aab", "aab"),
        ("a{2,3}?a", "aaaa", "aaa"),
    ] {
        assert_eq!(find(pattern, "", text), wanted, "/{pattern}/");
    }
}

#[test]
fn each_round_forgets_the_groups_of_the_last_one() {
    for (pattern, text, wanted) in [
        ("(?:(a)|b)*", "ab", "ab|-"),
        ("(z)((a+)?(b+)?(c))*", "zaacbbbcac", "zaacbbbcac|z|ac|a|-|c"),
        ("^(a(b)?)+$", "aba", "aba|a|-"),
        ("(a*)*", "b", "|-"),
        ("(?:(\\d+)x)?\\s+(\\d+)$", "  12", "  12|-|12"),
    ] {
        assert_eq!(find(pattern, "", text), wanted, "/{pattern}/");
    }
}

#[test]
fn a_lookbehind_reads_backwards() {
    assert_eq!(find("(?<=([ab]+)([bc]+))$", "", "abc"), "|a|bc");
    assert_eq!(find("(?<=\\$)\\d+(\\.\\d*)?", "", "cost $10.53"), "10.53|.53");
    assert_eq!(find("(?<!a)b", "", "ab bb"), "b");
    assert_eq!(find("(?<=\\1(a))b", "", "aab"), "b|a");
}

#[test]
fn lines_end_at_every_line_terminator() {
    assert_eq!(find("^b$", "m", "a\r\nb\u{2028}c"), "b");
    assert_eq!(find("^c$", "m", "a\r\nb\u{2028}c"), "c");
}

#[test]
fn a_long_text_needs_no_deep_stack() {
    let text = "ab".repeat(100_000);
    assert_eq!(Regex::new("^(?:a|b)*$", "").unwrap().exec(&text, 0).unwrap().end, 200_000);
    assert!(Regex::new("(?:a|b)*c", "y").unwrap().exec(&text, 0).is_none());
}

#[test]
fn a_hopeless_search_ends() {
    let text = "a".repeat(60);
    assert!(Regex::new("^(?:a+)+$", "").unwrap().exec(&(text + "b"), 0).is_none());
}

#[test]
fn character_classes_need_a_closing_bracket_at_each_level() {
    for flags in ["", "u", "v"] {
        for pattern in ["[", "[^", "[abc", r"[\]"] {
            assert!(Regex::new(pattern, flags).is_err(), "{pattern} / {flags}");
        }
        assert!(Regex::new("[]", flags).is_ok());
        assert_eq!(find(r"[\]]", flags, "]"), "]");
    }
    assert!(Regex::new("[[a]", "v").is_err());
    assert_eq!(find("[[a]]", "v", "a"), "a");
}

#[test]
fn groups_must_balance_without_a_wrapper() {
    for pattern in ["a)|(?:b", "(abc", "(?:abc", "(?=abc", "abc)"] {
        assert!(Regex::new(pattern, "v").is_err(), "{pattern}");
    }
    assert!(Regex::new("^(?:a)|(?:b)$", "v").is_ok());
    assert!(Regex::new(r"[(]\)", "v").is_ok());
}
